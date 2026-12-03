//! The start screen: a home screen, a picker per kind of route, the settings page and the ride list.
//!
//! It is the window's first face when no route was given on the command line, and it exists because
//! two decisions belong before the ride rather than inside it: **which route** and **what surface**
//! (street, gravel, mtb — the rolling resistance, which is what makes the ride cost what the rider's
//! real ride costs).
//!
//! It is shaped like the front end of a session, because that is what it is. The **home screen** is
//! what the window opens on: one button per kind of route ("Real route" = a GPX/TCX file of the
//! rider's own, "Virtual route" = a built-in session with no place behind it), the route that was
//! picked, the surface, and one amber button that begins the ride. A **picker** takes the place of
//! the home screen while a route is chosen, and hands the choice straight back. Importing lives on
//! the **settings page**: it is something done to the library once, not a step of every ride.
//!
//! Every page of this screen is laid out the same way — the same window padding, the same three text
//! tiers from [`crate::ui::style`], the page's action beside its `Back (esc)` button, and the small
//! lines in the bottom-left corner — so that moving between them is moving between pages of one
//! thing rather than between four different programs.
//!
//! Keyboard first, like the rest of the app: the rider is standing next to the bike, not hunting for
//! a cursor. The mouse works too, but nothing here needs it.

use std::path::PathBuf;

use egui::{Color32, RichText, Ui};

use crate::ble::session::Session;
use crate::config::{Config, Profile as ProfileConfig, Surface, SurfaceKind, SurfaceMode, View};
use crate::library::Library;
use crate::profiles::Profiles;
use crate::ride::Resistance;
use crate::training::TrainingProfile;
use crate::ui::connect::Connect;
use crate::ui::dialog::{Dialog, DialogAction};
use crate::ui::history::{HistoryAction, HistoryScreen, Picked};
use crate::ui::settings::{SettingsAction, SettingsScreen};
use crate::ui::style::{BODY_PT, CONTROL_PT, HOME_TITLE_PT, ROW_PT, TITLE_PT};
use crate::units::Units;

/// What the start screen wants the window to do next.
#[derive(Debug, Clone, PartialEq)]
pub enum StartAction {
    None,
    /// Close the window.
    Quit,
    /// Ride this file with this resistance.
    Ride(PathBuf, Resistance),
    /// Ride a training session (a built-in one, or one the rider designed) with this resistance.
    Profile(TrainingProfile, Resistance),
    /// Ride a **workout** from a file (`crate::erg`) with this resistance.
    ///
    /// Its own variant and not a `Profile`: a session is a list of distances and gradients, and a workout is
    /// a list of loads over time. Handing one to the code that rides the other would mean inventing the
    /// gradient a rider is not riding.
    Workout(crate::erg::ErgWorkout, Resistance),
    /// Give the Strava worker this job.
    ///
    /// The screen does not upload anything itself, and that is not a detail: the worker belongs to the app
    /// ([`crate::app`]), so an upload started from the ride list keeps going when the list is closed and
    /// when a ride begins. What the screen owns is the **question** — the box, and the row it named.
    Strava(crate::strava::Job),
}

/// Which library a picker lists: the two kinds of route this app rides, and the two buttons on the
/// home screen that lead to them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A file of the rider's own (GPX/TCX, in the library directory): a place that exists.
    Real,
    /// A built-in training session: a generated line with no place behind it.
    Virtual,
    /// A **workout** from a file (`.erg`): a load prescribed over time, with no place and no road behind it.
    ///
    /// A list of its own rather than a row among the sessions, because it is a different thing to pick: not a
    /// shape to ride for its metres, but a prescription to hold for its minutes.
    Workout,
}

impl Kind {
    /// The key that opens this picker too — in the button's tooltip, not in its label.
    fn key(self) -> &'static str {
        match self {
            Kind::Real => "r",
            Kind::Virtual => "v",
            Kind::Workout => "w",
        }
    }

    /// The heading of the picker.
    fn title(self) -> &'static str {
        match self {
            Kind::Real => "Real route",
            Kind::Virtual => "Virtual route",
            Kind::Workout => "Workout",
        }
    }

    /// The pictogram of the button that opens this list.
    fn icon(self) -> egui_material_icons::MaterialIcon {
        match self {
            Kind::Real => crate::ui::icons::ROUTE_FILE,
            Kind::Virtual => crate::ui::icons::SESSION,
            Kind::Workout => crate::ui::icons::WORKOUT,
        }
    }

    /// Which kind of **file** this list shows. The two folder lists are two windows onto one folder.
    fn file_kind(self) -> crate::profiles::FileKind {
        match self {
            Kind::Workout => crate::profiles::FileKind::Workout,
            _ => crate::profiles::FileKind::Route,
        }
    }

    /// Whether this list's rows carry the **editor's** squares and keys (a pencil, `n`, `e`) as well as the
    /// bin. The sessions do — a built-in session is a file like any other. The workouts do not: the editor
    /// draws routes, and a workout is a file from another program.
    fn edits(self) -> bool {
        self == Kind::Virtual
    }

    /// The squares a row of this list carries.
    fn controls(self) -> RouteControls {
        match self {
            Kind::Virtual => RouteControls::SESSION,
            Kind::Workout => RouteControls::WORKOUT,
            Kind::Real => RouteControls::NONE,
        }
    }
}

/// The sessions' list: no climb count (the picture *is* the shape), and the session's own sentence is the
/// row's tooltip, because a table has no column for a sentence.
const VIRTUAL_COLUMNS: [crate::ui::table::Column; 5] = [
    crate::ui::table::name("session"),
    crate::ui::table::number("distance"),
    crate::ui::table::number("up"),
    // The row's own two ways: change this route, drop this route. Squares at the right end, as in the ride
    // list — the heading says what they do, the tooltip repeats it, and there is no word to read twice.
    crate::ui::table::action("edit"),
    crate::ui::table::action("delete"),
];

/// The workouts' list: what a workout has instead of a road — how long it runs and the load it averages —
/// and the bin.
///
/// No pencil: the editor draws routes, and a workout is a file from another program, so the square that
/// would open a page full of nothing is not drawn at all rather than drawn and refused.
const WORKOUT_COLUMNS: [crate::ui::table::Column; 4] = [
    crate::ui::table::name("workout"),
    crate::ui::table::number("time"),
    crate::ui::table::number("load"),
    crate::ui::table::action("delete"),
];

/// What a picker's rows carry at the right end: the squares a row of *that* list has.
///
/// Painted rather than widgets, like the ride list's: the row is one allocated rect with a click sense, and
/// the table owns where a control sits — this only says what it looks like and what it is for. A picker of
/// real routes carries none (`edit` and `delete` both false), because a GPX file is not something this app
/// edits; a workout carries the bin alone, because its file is a rider's own file to drop.
struct RouteControls {
    edit: bool,
    delete: bool,
}

impl RouteControls {
    /// The two squares a session carries.
    const SESSION: Self = Self {
        edit: true,
        delete: true,
    };
    /// None: a GPX file is not something this app edits.
    const NONE: Self = Self {
        edit: false,
        delete: false,
    };
    /// The bin alone: a workout file can be dropped, but not opened in a route editor.
    const WORKOUT: Self = Self {
        edit: false,
        delete: true,
    };

    /// Which square index `control` is: the pencil is 0 when it is drawn, and the bin follows it.
    fn is_edit(&self, control: usize) -> bool {
        self.edit && control == 0
    }
}

impl crate::ui::table::RowControls for RouteControls {
    fn count(&self) -> usize {
        usize::from(self.edit) + usize::from(self.delete)
    }

    fn width(&self, _ui: &Ui, scale: f32, _control: usize) -> f32 {
        ROW_PT * scale * crate::ui::table::CONTROL_SIDE_OF_TEXT
    }

    /// Both can always be pressed: the editor opens a route that cannot be read only to say why, and the bin
    /// is exactly what a broken file is for.
    fn enabled(&self, _row: usize, _control: usize) -> bool {
        true
    }

    fn tip(&self, _row: usize, control: usize) -> Option<String> {
        Some(if self.is_edit(control) {
            "Changes this route - the editor, opened on its stretches".to_string()
        } else {
            "Deletes this file - it asks first".to_string()
        })
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        _row: usize,
        control: usize,
        hovered: bool,
        scale: f32,
    ) {
        use crate::ui::style::Plate;
        crate::ui::style::control_plate(
            painter,
            rect,
            if hovered {
                Plate::Hovered
            } else {
                Plate::Resting
            },
        );
        let (mark, colour) = if self.is_edit(control) {
            (crate::ui::icons::EDIT, crate::ui::style::GREY)
        } else {
            (crate::ui::icons::DELETE, crate::ui::style::FAULT)
        };
        crate::ui::style::control_mark(painter, rect, mark, ROW_PT * scale, colour);
    }
}

/// The trainer, strap and shifter the connection reported, in the order the ride's status line uses.
pub type HardwareNames = (Option<String>, Option<String>, Option<String>);

/// Everything a ride takes over from the start screen.
pub struct Hardware {
    pub session: Option<Session>,
    pub devices: HardwareNames,
    pub remote: Option<crate::input::Remote>,
}

/// What the rider picked: what the home screen names and what "Start ride" rides.
///
/// Every way to a route ends here — the two pickers and the ride list — and none of them starts
/// anything: the ride begins on the home screen, on the one amber button, and asks first.
#[derive(Debug, Clone, PartialEq)]
enum Choice {
    /// A training session — a built-in one or one the rider designed. It carries its own stretches, so
    /// nothing about it can go missing; it is a copy rather than a reference because the book it came
    /// from can be reloaded and written to, and a route picked before that must not change under the
    /// rider (see [`crate::profiles::Profiles`]).
    Profile(TrainingProfile),
    /// A **workout** out of the same folder: a `.erg` file's prescription, with no road under it. Its own
    /// variant, because it is what the ride is asked for rather than what is under the wheels.
    Workout(crate::erg::ErgWorkout),
    /// One of the rider's own files, by its place in the library. An index rather than the path, so a
    /// file that was replaced under the choice is caught by [`StartScreen::start`] instead of being
    /// ridden as something else.
    Library(usize),
    /// A route that lives **outside** the library: a ride's own recorded file, picked out of the ride
    /// list. By path, because there is no library row to point at.
    RideFile { path: PathBuf, name: String },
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
            &profile.name,
            Some(profile.distance_m()),
            Some(profile.gain_m())
        ),
        profile.note
    )
}

/// The same line for a **workout**: what it is called, how long it runs and the load it averages — the
/// numbers a rider decides by, in the order the row shows them.
fn workout_line(workout: &crate::erg::ErgWorkout) -> String {
    format!(
        "{}  -  {} at an average of {:.0} W",
        workout.name,
        Units::format_duration(workout.duration_s()),
        workout.average_w()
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
    /// Nothing: a box that only has to be read.
    Nothing,
    /// Deleting the virtual route whose file is named here — asked, because the file is the route.
    DeleteRoute {
        path: std::path::PathBuf,
        name: String,
    },
    /// Leaving the route editor with a draft that was changed: the one way off that page which loses work, so
    /// it is asked. Nothing travels with it — the page it is about raised it and is still open behind the box.
    DiscardDraft,
    /// Deleting the ride whose **sidecar** is named here, and what to call it in the report — the words of
    /// the row the question named, so the deletion is about that ride and the line after it says which.
    Delete {
        sidecar: std::path::PathBuf,
        what: String,
    },
    /// Handing this ride to Strava. The job is already built — what the box answers is *whether*, and the
    /// answer leaves for the worker as it is.
    Upload { job: crate::strava::Job },
    /// Connecting to Strava: the box that comes up when an upload found no token.
    ///
    /// Asked **after** the failure and not before the attempt: whether the app has a token is Strava's
    /// answer to a real request (or the absence of one), and a page that guessed would either nag a rider
    /// who is connected or stay silent for one who is not.
    Authorize,
}

/// The start screen's state.
pub struct StartScreen {
    library: Library,
    /// The training sessions the virtual-route picker lists: the built-in ones and the rider's own.
    ///
    /// It lives here for the same reason the library does — this screen is where routes are listed, and a
    /// ride is handed its route rather than reading a list — and it is loaded **once**, so a file edited
    /// by hand is one `reload` away instead of a question per frame.
    profiles: Profiles,
    /// Which list of routes is in the place of the home screen, if either is. `None` — with no
    /// settings page and no ride list open — is the home screen itself, so "which page is up" is
    /// read off these three fields instead of being kept beside them where it could disagree.
    picker: Option<Kind>,
    /// The route the rider picked on a picker: what the home screen names and what its one amber
    /// button rides. `None` until something is picked — the home screen then says so and the button
    /// is not enabled.
    choice: Option<Choice>,
    /// Where each picker's cursor stands, so returning to a list does not lose the rider's place.
    profile_cursor: usize,
    /// Where the workouts' list stands — its own cursor, because the folder's two lists are read apart.
    workout_cursor: usize,
    file_cursor: usize,
    /// The settings page, while it is open. `None` means the home screen is what is up.
    settings: Option<SettingsScreen>,
    /// The ride list, while it is open — the archive in the place of the home screen, which is where
    /// a rider goes looking for a route they have already ridden.
    history: Option<HistoryScreen>,
    /// The route editor, while it is open: the page that designs a virtual route.
    ///
    /// It **writes nothing itself** — this screen owns the folder, the same split the settings page makes.
    /// It is opened from the virtual-route picker, because that is where the routes it makes are listed.
    editor: Option<crate::ui::editor::EditorScreen>,
    /// A box over the screen, and what its affirmative answer means.
    dialog: Option<(Dialog, Ask)>,
    /// The Bluetooth session, while the rider is on the way to a ride.
    ///
    /// The connection moved here from the ride view (2026-07): the scan now runs while the route is
    /// being picked and the rider is still clipping in, the start-up rows are shown *here* instead of
    /// on the ride's screen, and the ride takes the session over when it begins — so the ride view
    /// has the whole window for the ride and never opens with a scan.
    session: Option<Session>,
    /// What the connection came to, drawn in the column on the right.
    connect: Option<Connect>,
    /// The handlebar remote, while the rider has it connected to the app.
    ///
    /// It belongs here for the same reason the session does — and for one more: its reader holds the
    /// device **exclusively**, so from the moment Connect is pressed the desktop stops seeing the
    /// remote's keys. A reader that only started with the ride left the volume keys to the system while
    /// the rider was getting ready, which is exactly how it was reported ("nur z.B. Lauter anstatt
    /// schaltung").
    remote: Option<crate::input::Remote>,
    /// When the configured remote was last looked for after it could not be opened.
    ///
    /// Pressing *Connect* opens the reader once. A remote whose radio is still coming back is not
    /// in the kernel's list at that moment, and the row then stayed grey for the whole session
    /// ("nach einem manuellen disconnect wird die Schaltung nicht neu verbunden; ich starte dann
    /// die app neu") — so the search is repeated, quietly, until the device answers.
    remote_looked_at: Option<std::time::Instant>,
    /// What the connection column says about the fan. The fan's worker lives in the root — a fan is
    /// not a thing of the ride: it runs before one and after one — and this is the row it draws there.
    fan: Option<crate::ui::connect::FanRow>,
    /// `--no-ble`: the ride is driven synthetically, so there is no session to open.
    sim_speed_kmh: Option<f64>,
    /// `--scan`: how long the scan for the trainer and the strap may take.
    scan_seconds: Option<u64>,
    /// The config as the screen has it: kept so the settings page can be opened from the list, and
    /// so what it saved can be picked up again. The fields below mirror the parts the list needs.
    config: Config,
    /// The surfaces and their rolling resistance, as the config has them.
    surface: Surface,
    /// The surface chosen for this ride; starts at the config's.
    kind: SurfaceKind,
    difficulty: f64,
    /// The **view** the ride will be shown in: chosen here, before the ride, because "what do I want to look
    /// at for the next hour" is a decision about the ride and not about the app's settings.
    view: View,
    /// What the last import (or a refused start) said — in the foot of the screen, and in the
    /// terminal, where it survives the screen.
    status: Option<String>,
    /// Whether that line is a fault: the same line, in the colour faults are written in.
    status_is_error: bool,
    profile_cfg: ProfileConfig,
    /// The difficulty and surface the config starts with: what a choice made here is
    /// compared against before it is written back.
    configured_difficulty: f64,
    configured_kind: SurfaceKind,
    /// The view the config starts with — what a choice made here is compared against before it is written
    /// back, so a screen that was not touched rewrites nothing.
    configured_view: View,
    /// The config file a choice made by feel is written back to.
    config_path: PathBuf,
    scale: f32,
    /// The measured widths of the picker's table — the shared table keeps them across frames.
    picker_widths: crate::ui::table::Widths,
    /// The picture of a route file, keyed by its path: a route's shape is not in its library row, so the
    /// file is parsed again — once per file, ever.
    pictures: std::collections::HashMap<PathBuf, Vec<f64>>,
    /// How tall the foot of the screen was last time it was drawn.
    ///
    /// egui lays a panel out from the height it had **last frame**, so the frame in which the foot grows
    /// draws it with its lines cut off — and a screen with nothing else to do has no reason to draw the
    /// frame that would settle it. The screen asks for that frame itself.
    foot_height: f32,
    /// The project's mark, as the home screen's head — [`Ok`] once it is uploaded, and the `Err` is kept
    /// beside it so a picture that will not decode is decoded (and reported) **once**, not on every frame
    /// of a screen that redraws sixty times a second.
    logo: Option<Result<egui::TextureHandle, String>>,
}

impl StartScreen {
    pub fn new(
        config: &Config,
        config_path: &std::path::Path,
        difficulty_override: Option<f64>,
        surface_override: Option<SurfaceKind>,
    ) -> Self {
        let library = Library::load(&config.data_dir().join("routes"), &config.profile);
        let profiles = Profiles::load(config);
        let difficulty = difficulty_override.unwrap_or(config.difficulty.scale);
        // The picker opens on the first route that can actually be ridden. Read here rather than in
        // the picker, so a fresh screen never lands on a row it cannot ride.
        let file_cursor = library.first_usable().unwrap_or(0);
        let mut screen = Self {
            session: None,
            connect: None,
            remote: None,
            remote_looked_at: None,
            fan: None,
            sim_speed_kmh: None,
            scan_seconds: None,
            settings: None,
            history: None,
            editor: None,
            dialog: None,
            config: config.clone(),
            picker: None,
            // Nothing is picked yet: the home screen says so and its button waits for a pick. The
            // screen deliberately does **not** preselect the first route of the library — a ride that
            // is what was highlighted when the window opened is a ride nobody chose.
            choice: None,
            profile_cursor: 0,
            workout_cursor: 0,
            file_cursor,
            library,
            profiles,
            surface: config.surface,
            // `--surface` pins one for this run; otherwise the config's is preselected
            // and the screen is free to change it.
            kind: surface_override.unwrap_or(config.surface.kind),
            difficulty,
            view: config.ui.view,
            status: None,
            status_is_error: false,
            profile_cfg: config.profile.clone(),
            configured_difficulty: difficulty,
            configured_kind: surface_override.unwrap_or(config.surface.kind),
            configured_view: config.ui.view,
            config_path: config_path.to_path_buf(),
            scale: config.ui.text_scale.clamp(0.6, 4.0),
            picker_widths: crate::ui::table::Widths::default(),
            pictures: std::collections::HashMap::new(),
            foot_height: 0.0,
            // Not uploaded yet: the first frame that draws the home screen does it, and the label it is
            // drawn *instead of* is only there for a picture that will not decode.
            logo: None,
        };
        // A profiles file with a typo in it is said once, in the foot, where a fault is written — the
        // built-in sessions still work, and a rider who wrote the file wants to know why one route is
        // missing rather than finding it gone without a word.
        for problem in screen.profiles.problems().to_vec() {
            screen.complain(problem);
        }
        screen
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
        self.view = config.ui.view;
        self.config = config;
    }

    /// The view this ride will be shown in, and the one that actually works on the route picked.
    pub fn view(&self) -> View {
        self.view.for_ride(self.has_place(), self.is_workout())
    }

    /// Whether the route picked is a **workout** (an `.erg`): a load prescribed over time, with no gradient
    /// and no place. Everything that only means something on a road is switched off for it — asked here, in
    /// one place, so the chips and the keys cannot disagree about it.
    pub fn is_workout(&self) -> bool {
        matches!(self.choice, Some(Choice::Workout(_)))
    }

    /// Whether the route picked is a place that exists — only then is there a map to draw.
    pub fn has_place(&self) -> bool {
        matches!(
            self.choice,
            Some(Choice::Library(_)) | Some(Choice::RideFile { .. })
        )
    }

    pub fn kind(&self) -> SurfaceKind {
        self.kind
    }

    /// Re-read the library (the ride view can come back here after a ride).
    ///
    /// The picker goes back to the first usable row: a file that was imported or removed while the
    /// ride ran must not leave the cursor on a row that is a different route now.
    pub fn reload(&mut self) {
        self.library = Library::load(&self.library.dir.clone(), &self.profile_cfg);
        self.file_cursor = self.library.first_usable().unwrap_or(0);
        self.status = None;
        // The connection is **not** touched here. It used to be dropped with the words "the ride took the
        // session with it" — a ride hands it back now ([`StartScreen::adopt_hardware`]), and the connection is a
        // property of the app rather than of one ride: a rider who has finished a route wants the next one
        // on the same links, without a second handshake.
    }

    /// Take the hardware back from a ride that just ended, with what it came to.
    ///
    /// Called from the one place a ride ends. The session and the remote reader go back to the screen that
    /// opened them, so the trainer stays awake, the handshake is not repeated, and the remote's exclusive
    /// grab never lapses in between — otherwise the desktop gets the volume keys back for as long as the
    /// rider is looking at the route list.
    ///
    /// A ride that ended *because* the link went hands back nothing (`session` is `None` by then), and the
    /// column honestly goes back to "nothing connected yet".
    pub fn adopt_hardware(
        &mut self,
        mut session: Option<Session>,
        remote: Option<crate::input::Remote>,
        devices: &HardwareNames,
    ) {
        if let Some(session) = session.as_mut() {
            // Back on the start screen: nobody is riding, so the trainer's silence is not a fault.
            session.set_riding(false);
        }
        self.session = session;
        self.remote = remote;
        if self.connect.is_none() {
            self.connect = Some(Connect::new(
                self.sim_speed_kmh,
                self.remote_label().as_deref(),
            ));
        }
        if let Some(connect) = self.connect.as_mut() {
            // The rows are the *result* of a connection: this one is still standing, so it is filled in
            // rather than left as the empty rings of an attempt that has not started — and whether it is
            // **ready** is the session's answer, not this column's memory of the last attempt: a ride
            // handed back a connection that is through the handshake, and the app must not announce
            // "trainer ready - the ride can start" a second time for it.
            connect.restart(self.session.as_ref().is_some_and(Session::is_ready));
            connect.set_devices(devices);
            // The handlebar remote is not a BLE device and is therefore not in `devices` (that triple is
            // the session's): its row comes from the reader, which is handed back with the session — and
            // without this the shifter row read "not connected" after every ride while the remote went on
            // shifting happily.
            let label = self.remote.as_ref().map(|remote| remote.label.clone());
            connect.set_remote(label);
        }
    }

    /// Tell the screen how a ride is launched: `--no-ble` at a synthetic speed, and the scan window.
    ///
    /// A builder rather than two more arguments, because this screen is constructed in a dozen tests
    /// that care about the form and not about the radio.
    pub fn with_ble(&mut self, sim_speed_kmh: Option<f64>, scan_seconds: Option<u64>) -> &mut Self {
        self.sim_speed_kmh = sim_speed_kmh;
        self.scan_seconds = scan_seconds;
        // The block is built here rather than when something is connected: it is the **panel** that
        // tells the rider there is nothing connected yet, so it has to exist before there is anything
        // to say ("damit ich bestimmen kann, wann die Geräte verbunden werden sollen").
        self.connect = Some(Connect::new(sim_speed_kmh, self.remote_label().as_deref()));
        self
    }

    /// The handlebar remote as the kernel names it, when the config names one.
    fn remote_label(&self) -> Option<String> {
        let wanted = self.config.devices.shifter_name.trim().to_string();
        if wanted.is_empty() {
            return None;
        }
        Some(
            crate::input::find(&crate::input::read(), &wanted)
                .map_or(wanted.clone(), |device| device.name.clone()),
        )
    }

    /// Hand the fan's row to the connection column (or take it away when no fan is assigned).
    pub fn set_fan(&mut self, fan: Option<crate::ui::connect::FanRow>) {
        self.fan = fan;
    }

    /// How often a configured remote that is not there is looked for again. The device can be gone
    /// for as long as its radio takes, and every press while it is gone does nothing.
    const REMOTE_LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(5);

    /// Whether a connection is up (or a synthetic ride needs none at all).
    fn connected(&self) -> bool {
        self.session.is_some() || self.sim_speed_kmh.is_some()
    }

    /// The Connect button: open the connection, or give it up again.
    ///
    /// The button decides *when* the hardware is woken — a screen that connected the trainer because a
    /// route was highlighted would take the device away from whatever else the rider has it paired to.
    fn toggle_connection(&mut self) {
        if self.session.is_some() {
            if let Some(mut session) = self.session.take() {
                session.stop();
            }
            // Giving the remote back is part of disconnecting: the grab goes with the reader, and the
            // desktop gets its keys again.
            self.remote = None;
            self.connect = Some(Connect::new(
                self.sim_speed_kmh,
                self.remote_label().as_deref(),
            ));
            self.say("disconnected".into());
            return;
        }
        if let Some(connect) = self.connect.as_mut() {
            // A fresh attempt: nothing of the last one is kept, the ready banner included.
            connect.restart(false);
        }
        self.connect_now();
    }

    /// Keep the connection moving, and print its conversation where every other line goes.
    fn poll_connection(&mut self) {
        // A press from the remote while the rider is still on this screen is read and dropped: the queue
        // has to be empty when the ride takes the very same reader over, or a key pressed while choosing a
        // route would shift a gear inside the ride.
        //
        // Draining it is also what lets a reader whose device was re-created find it again — the reader
        // looks for it on its own (see [`crate::input::Remote`]), so its row comes back by itself.
        if let Some(remote) = self.remote.as_mut() {
            while remote.direction().is_some() {}
        }
        self.look_for_the_remote_again();
        // The shifter row is a claim about shifting: a reader that has ended must not wear a tick.
        self.sync_remote_row();
        let (Some(session), Some(connect)) = (self.session.as_mut(), self.connect.as_mut()) else {
            return;
        };
        for line in connect.poll(Some(session)) {
            println!("{line}");
        }
        // A session that ended by itself — the trainer went to sleep, the link went, the radio said so.
        // The screen lets go of it: a dead session would otherwise stay in the column as a full set of
        // ticks, keep the button reading "Disconnect", and be handed to a ride that then has no resistance
        // at all ("trotzdem gestartet ... keine Fahrt möglich").
        if let Some(reason) = connect.take_ended() {
            if let Some(session) = self.session.as_mut() {
                session.stop();
            }
            self.session = None;
            // A fault, not a note: this is the line that explains why the Start button is gone.
            self.complain(format!("connection ended - {reason}"));
        }
    }

    /// Look for the configured remote again, quietly, while it is not there.
    ///
    /// Only when the config names one (an empty name means "no remote": hunting for nothing would be
    /// a look every five seconds for a device the rider does not have), and at most every
    /// [`StartScreen::REMOTE_LOOK_AGAIN`]. The check opens the node exclusively and gives it straight
    /// back — the same question the form asks — so a device that is there but held by somebody else is
    /// not opened here.
    fn look_for_the_remote_again(&mut self) {
        let wanted = self.config.devices.shifter_name.trim().to_lowercase();
        if wanted.is_empty() || self.remote.is_some() {
            return;
        }
        let now = std::time::Instant::now();
        if self
            .remote_looked_at
            .is_some_and(|at| now.duration_since(at) < Self::REMOTE_LOOK_AGAIN)
        {
            return;
        }
        self.remote_looked_at = Some(now);
        if !crate::input::readiness(&crate::input::read(), &wanted).usable() {
            return;
        }
        // Found: `Remote::start` is the one place that opens it, and it says so in the log.
        self.remote = crate::input::Remote::start(&self.config);
    }

    /// The remote's row, as the reader really is: a lost reader ticks nothing. The name stays, so the
    /// rider reads "there, but dead" instead of a green tick over keys that do nothing.
    fn sync_remote_row(&mut self) {
        let label = self
            .remote
            .as_ref()
            .filter(|remote| !remote.lost())
            .map(|remote| remote.label.clone());
        let Some(connect) = self.connect.as_mut() else {
            return;
        };
        connect.set_remote(label);
    }

    /// Open the connection — on the Connect button, and on the way into a ride that was handed in on
    /// the command line. Idempotent; a failure is said on the screen and not retried, because the radio
    /// is not something to hammer.
    fn connect_now(&mut self) {
        if self.connected() {
            return;
        }
        // The foot's line is a **state**, so it speaks now: *disconnected* was true a moment ago and
        // is not what this screen is doing any more. It used to stay under *Start ride* through the
        // next connection ("bleibt noch 'disconnected' stehen").
        self.status = None;
        self.status_is_error = false;
        // The remote is the app's from here on: one reader, one exclusive grab — and the ride later takes
        // that same reader over instead of opening a second one.
        if self.remote.is_none() {
            self.remote = crate::input::Remote::start(&self.config);
            let label = self.remote.as_ref().map(|remote| remote.label.clone());
            if let Some(connect) = self.connect.as_mut() {
                connect.set_remote(label);
            }
        }
        match Session::start(&self.config, self.scan_seconds) {
            Ok(mut session) => {
                println!(
                    "scanning for \"{}\" ({} s) ...",
                    self.config.trainer.name_match, session.scan_seconds
                );
                // Nobody is riding yet: a trainer that goes quiet while the rider is still choosing must
                // not end the connection ("wenn ich zu lange warte ... nach dem Go!").
                session.set_riding(false);
                self.session = Some(session);
            }
            Err(err) => {
                self.say(format!("Bluetooth unavailable: {err:#}"));
            }
        }
    }

    /// Hand the connection to the ride that is starting: the session, and what it came to.
    pub fn take_hardware(&mut self) -> Hardware {
        // From here a ride *is* being ridden, and the trainer's silence becomes a fault again.
        if let Some(session) = self.session.as_mut() {
            session.set_riding(true);
        }
        // A route handed in on the command line (`rustbike route.gpx`) never passed through the Connect
        // button, so the connection may not be up: open it here rather than ride without a trainer.
        self.connect_now();
        let devices = self
            .connect
            .as_ref()
            .map(Connect::devices)
            .unwrap_or((None, None, None));
        Hardware {
            session: self.session.take(),
            devices,
            remote: self.remote.take(),
        }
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
        // A workout asks the trainer for a **power** rather than a slope, so the surface is not sent at all.
        // Said plainly instead of naming a surface that nothing would use.
        if self.is_workout() {
            return "surface - not sent on a workout: its trainer is asked for a power, not a slope"
                .to_string();
        }
        let crr = self.surface.crr_of(self.kind);
        match self.surface.mode {
            SurfaceMode::Grade => format!(
                "surface {} (crr {crr:.3} = {:+.1} % constant)",
                self.kind.as_str(),
                Surface::grade_pct_of(crr),
            ),
            SurfaceMode::Crr => format!(
                "surface {} (crr {crr:.3} sent as FTMS Crr)",
                self.kind.as_str(),
            ),
        }
    }

    /// The project's mark, uploaded the first time the home screen draws its head.
    ///
    /// The handle stays on the screen because a texture belongs to the context that made it: a new run (and
    /// every test) makes its own, and none of them can hand a dead texture to another context.
    fn take_logo(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        if self.logo.is_none() {
            let art = crate::ui::logo::texture(ctx);
            if let Err(err) = &art {
                let err = err.clone();
                self.say(err);
            }
            self.logo = Some(art);
        }
        match self.logo.as_ref() {
            Some(Ok(handle)) => Some(handle.clone()),
            // Already reported, and the printed name is back in its place.
            _ => None,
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

    /// Say that the upload of one ride is under way — so the row's own control says *Uploading* and cannot
    /// be pressed a second time — and say what happened when it is over.
    pub fn uploading(&mut self, sidecar: &std::path::Path, yes: bool) {
        if let Some(history) = self.history.as_mut() {
            history.uploading(sidecar, yes);
        }
    }

    /// What the list's own work answered, in this screen's foot — an upload, a picture, a delete. A finished
    /// one is a line and a fault is a fault, so the two take the colours every other line on this screen takes.
    pub fn report(&mut self, text: String, is_fault: bool) {
        if is_fault {
            self.complain(text);
        } else {
            self.say(text);
        }
    }

    /// Put up the box that offers the way to a connection, for an upload that found no token.
    pub fn ask_to_authorize(&mut self, why: String) {
        self.picker = None;
        self.settings = None;
        self.dialog = Some((
            Dialog::question(
                "Connect to Strava?",
                format!(
                    "{why}\n\nrustbike needs your permission once: a browser opens, you allow the upload, and the token stays on this machine."
                ),
                "Connect",
                "Not now",
            ),
            Ask::Authorize,
        ));
    }

    /// Read the archive again, because a ride in it changed — the row now says *Uploaded*, or that its
    /// file was handed to Strava's upload page by hand.
    pub fn reload_history(&mut self) {
        if let Some(history) = self.history.as_mut() {
            let config = self.config.clone();
            let dir = config.data_dir().join("rides");
            history.reload(&config, &dir);
        }
    }

    /// Report a failure from the outside (a route that would not load).
    pub fn fail(&mut self, text: String) {
        // Back to the home screen: a ride that would not start is a message the rider has to be able
        // to read, and the home screen is where a page's lines are. What was picked stays picked —
        // the line names what could not be ridden, and the surface is still the rider's choice.
        self.picker = None;
        self.history = None;
        self.settings = None;
        self.complain(format!("cannot ride it: {text}"));
    }

    /// Open the ride list: read the archive. A directory that cannot be read is the one thing that has to
    /// reach the **screen** — there is then nothing to look at, and a rider has to know why (and it is a fault,
    /// so it takes the colour a fault is written in, like every other refusal on this screen).
    ///
    /// Otherwise the page says nothing. It used to announce itself with „history: 93 ride(s) in
    /// /home/tobias/.local/share/rustbike/rides" — and that line then stood in the foot after a detour through
    /// the settings page, naming a path and repeating a count the table's own caption already carries. Where the
    /// files live is the settings page's business („Interna gehören ins Terminal, nicht ins Fenster"); the
    /// terminal keeps the line, because it is worth having when something is wrong.
    fn open_history(&mut self) {
        let mut history = HistoryScreen::new();
        let dir = self.config.data_dir().join("rides");
        history.load(&self.config, &dir, &self.profiles);
        match history.failed().map(str::to_string) {
            Some(err) => self.complain(format!("cannot read the history: {err}")),
            None => println!("history: {} ride(s) in {}", history.rides(), dir.display()),
        }
        self.history = Some(history);
    }

    /// The ride list, while it is open: its keys, and then the table itself.
    ///
    /// A picked row hands **its route** back, exactly as a picker does — the ride list is the third way to
    /// a route, not a second way to start one. The home screen then names it, and the ride begins there on
    /// the one amber button (which asks first). A route that will not load comes back to the home screen
    /// with the reason — see [`StartScreen::fail`].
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
        let mut picked = None;
        let mut delete = None;
        let mut picture: Option<(std::path::PathBuf, String, Option<u64>)> = None;
        let mut hand_over: Option<(std::path::PathBuf, std::path::PathBuf, String)> = None;
        let mut upload: Option<(String, String, crate::strava::Job, Option<f64>)> = None;
        match crate::ui::style::padded(ui, |ui| history.show(ui, &self.config, true)) {
            HistoryAction::None => {}
            HistoryAction::Close => leave = true,
            // Picking a row does not start anything: the route is taken over to the home screen, where the
            // rider sees what is about to be ridden and starts it — the same two steps as a picker, so
            // every way to a route behaves alike. A ride that was a **workout** is taken over as that
            // workout: the recorded track of one is not a road, and the prescription is in the ride's own
            // files — so the screen, the ride and the list all say the same thing about it.
            HistoryAction::Pick(Picked::File {
                path,
                name,
                workout,
                prescription,
            }) => {
                let (choice, note) = taken_over(path, name, workout, prescription);
                self.status = note;
                picked = Some(choice);
            }
            HistoryAction::Pick(Picked::Profile(profile)) => {
                picked = Some(Choice::Profile(profile));
            }
            // Deleting is asked before it is done, and the question names the ride: what a rider presses is
            // one row of a table of identical-looking rows, so the box has to say *which* one goes.
            HistoryAction::Delete { sidecar, what } => {
                delete = Some((sidecar, what));
            }
            // Drawing a ride's picture is **not** a question — nothing is changed and nothing leaves the
            // machine — so the row's ask is carried out, below, as soon as the frame that asked for it is
            // over (a box takes its keys out of the frame, but writing a file needs no box at all).
            HistoryAction::Picture {
                sidecar,
                what,
                activity,
            } => {
                picture = Some((sidecar, what, activity));
            }
            // Handing the ride over **by hand** is not a question either, for the same reason: the app opens a
            // window and shows a file, and nothing leaves the machine on its own account. What it does leave
            // behind is a note in the ride's own sidecar — the app's own act, nothing about Strava.
            HistoryAction::HandOver { sidecar, tcx, what } => {
                hand_over = Some((sidecar, tcx, what));
            }
            // An upload is asked about too, and the question names the ride the same way the delete does.
            // The **job** is built here, from the row the rider pressed and the config as it stands, so the
            // box has nothing left to work out when it is answered. A ride that was handed over by hand
            // travels with the time it was, so the question can say that a second copy may be coming.
            HistoryAction::Upload {
                sidecar,
                tcx,
                name,
                what,
                handed_over,
            } => {
                upload = Some((
                    what,
                    name.clone(),
                    crate::strava::Job::Upload {
                        client: crate::strava::Client::from_config(&self.config),
                        external_id: crate::strava::external_id_of(&tcx),
                        sidecar,
                        tcx,
                        name,
                    },
                    handed_over,
                ));
            }
        }
        if let Some((sidecar, what)) = delete {
            self.dialog = Some((
                Dialog::question(
                    "Delete this ride?",
                    format!("{what}\nits ride file, its record and its journal are deleted"),
                    "Delete",
                    "Keep",
                ),
                Ask::Delete { sidecar, what },
            ));
        } else if let Some((what, name, job, handed_over)) = upload {
            let mut message = format!(
                "{what}\nit goes to your Strava account as \"{name}\"\n\nthe ride stays here — uploading only copies it"
            );
            // A file already taken to Strava's upload page by hand: the app cannot know whether it arrived,
            // so the question says so before a second copy goes up. Only Strava's own answer can settle it —
            // and this app cannot read that answer without the API.
            if let Some(at) = handed_over {
                message.push_str(&format!(
                    "\n\nits file was already taken to Strava's upload page by hand on {} — only upload it here if it did not arrive",
                    crate::history::format_started(at, crate::history::local_offset())
                ));
            }
            self.dialog = Some((
                Dialog::question("Upload this ride to Strava?", message, "Upload", "Cancel"),
                Ask::Upload { job },
            ));
        } else if let Some((sidecar, what, activity)) = picture {
            self.draw_picture(&sidecar, &what, activity);
        } else if let Some((sidecar, tcx, what)) = hand_over {
            self.hand_over(&sidecar, &tcx, &what);
        } else if let Some(choice) = picked {
            self.take_route(choice);
        } else if leave {
            self.history = None;
        }
        action
    }

    /// Ask whether now is the time: the ride begins on the answer, and `escape`, the other button or a
    /// click beside the box leaves the screen as it was.
    ///
    /// Every way into a ride comes through here — the home screen's button, `enter` there, and a ride picked
    /// out of the archive — so that picking a route and starting a ride behave the same way.
    ///
    /// It **asks nothing** ("Bestätigungsdialog beim Start kann raus"): the ride begins. What used to be
    /// questioned twice is now guarded once, and by the screen itself: the Start button exists only while
    /// the hardware is in, and only once a route is picked — a rider who presses it has already decided.
    /// A route that cannot be ridden is still not a ride: that is a line in the foot with the reason.
    fn start_asked(&mut self) -> StartAction {
        self.start()
    }

    /// Draw one ride's picture and show it where it landed.
    ///
    /// The card is written from the ride's own files ([`crate::card`]) and the file manager is then asked to
    /// show it, **selected** — so the next gesture is a drag onto the activity's Media box on Strava, which is
    /// the only way a picture gets there: the API takes no media. A file manager that will not open (no
    /// desktop, a session without one) is not a failure of the picture: the line names the file anyway.
    ///
    /// **Where the ride is already on Strava, the page follows**: the activity's edit page is opened in the
    /// browser, which is the page the Media box sits on — the rider then drags the selected file into the
    /// window that is already in front of him, instead of looking the activity up himself. Nothing is sent
    /// and nothing is asked (a browser is a window, not a request), and it happens **only** where there is an
    /// activity id: a ride Strava has not seen has no page of its own, and the square stays what it was.
    fn draw_picture(&mut self, sidecar: &std::path::Path, what: &str, activity: Option<u64>) {
        match crate::card::write_for(&self.config, sidecar) {
            Ok(path) => {
                let mut text = format!("{what} - picture: {}", path.display());
                if let Err(err) = crate::desktop::reveal(&path) {
                    text.push_str(&format!(" (could not be shown: {err:#})"));
                }
                if let Some(id) = activity {
                    let url = crate::strava::activity_url(id);
                    match crate::desktop::open_url(&url) {
                        Ok(()) => text.push_str(&format!(" - opened {url}")),
                        // The picture is written and shown either way, so this is said and not reported as
                        // a fault: the browser is one way to the same place the rider can walk himself.
                        Err(err) => text.push_str(&format!(" (could not open {url}: {err:#})")),
                    }
                }
                self.report(text, false);
            }
            Err(err) => self.report(format!("the picture could not be drawn: {err:#}"), true),
        }
    }

    /// Hand one ride's file to Strava **by hand** — the way that needs no API application at all.
    ///
    /// The ride's own TCX (the file the recorder wrote, the same one the API would upload) is shown in the file
    /// manager **selected**, and Strava's own upload page opens in the browser. That is the whole of it: the
    /// rider presses *Choose files* there — Strava's own words for it — and the dialog is already standing in
    /// the archive folder. **Not** the clipboard, and not a filled-in form: a browser's file box cannot be
    /// filled from outside, and a path pasted into it is not a file (which is why it is the file that is shown,
    /// not its name copied).
    ///
    /// **It cannot say whether the ride arrived.** No request is made, so there is no answer to read — no upload
    /// id, no `duplicate` — and no tick is written: a tick the app invented would be the one lie this archive
    /// must not tell. What **is** written is a note that the hand-over happened ([`crate::history::mark_handed_over`]),
    /// so the row stops offering it and the API upload's question can say beforehand that the file was already
    /// taken to that page.
    ///
    /// **And the API upload afterwards does not settle it either** (measured 2026-11-08): a ride handed over
    /// here and then sent through the API was answered with an activity id and **no** `duplicate` notice, so
    /// the app cannot tell a fresh upload from one Strava already had — pressing *Upload* on a ride that went
    /// up by hand may be the same activity and may be a second copy. So the upload stays possible, and its
    /// question carries the hand-over's time and warns.
    fn hand_over(&mut self, sidecar: &std::path::Path, tcx: &std::path::Path, what: &str) {
        // The list is built from the sidecars, so a ride whose file was deleted is still a row — and showing a
        // file that is not there would open a file manager on nothing.
        if !tcx.exists() {
            self.report(format!("this ride's file is gone: {}", tcx.display()), true);
            return;
        }
        let mut text = format!("{what} - {} is shown in the file manager", tcx.display());
        if let Err(err) = crate::desktop::reveal(tcx) {
            text.push_str(&format!(" (could not be shown: {err:#})"));
        }
        let page = crate::strava::UPLOAD_PAGE;
        match crate::desktop::open_url(page) {
            Ok(()) => text.push_str(&format!(
                " - opened {page}; pick the file there. This app cannot tell whether it arrived"
            )),
            Err(err) => text.push_str(&format!(" (could not open Strava's upload page: {err:#})")),
        }
        // Written down so the row stops offering the same hand-over and the API upload can say beforehand
        // that this file was already taken to that page. It is a note about the app's own act, nothing more —
        // and it is **best effort**: the rider was shown the file either way, and a note that failed must not
        // hide that.
        match crate::history::mark_handed_over(sidecar, crate::strava::now_unix() as f64) {
            Ok(()) => {
                // The list is read again rather than one row patched: the sidecar is the index, and a list
                // that showed something else than the file would be this screen disagreeing with the disk.
                self.reload_history();
            }
            Err(err) => text.push_str(&format!(" (the hand-over could not be noted: {err:#})")),
        }
        self.report(text, false);
    }

    /// Delete one ride out of the archive, and read the list again.
    ///
    /// The list is read again rather than the deleted row dropped out of it: the sidecars **are** the index
    /// (`crate::history`), so the files going away is what "deleted" means, and a list that kept a row the
    /// disk no longer has would be this screen lying about the archive. A deletion that fails says so —
    /// a row that went without a word would leave the rider guessing whether his ride is gone.
    fn delete_ride(&mut self, sidecar: &std::path::Path, what: &str) {
        match crate::history::delete_ride(sidecar) {
            Ok(gone) => {
                // The files are the detail; the terminal is where detail lives ("Interna gehören ins
                // Terminal").
                println!(
                    "deleted {}",
                    gone.iter()
                        .map(|path| path.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                let dir = self.config.data_dir().join("rides");
                if let Some(history) = self.history.as_mut() {
                    history.reload(&self.config, &dir);
                    history.say(format!("deleted {what}"));
                }
            }
            Err(err) => self.complain(format!("could not delete the ride: {err:#}")),
        }
    }

    /// The settings page, while it is open: its keys, and then the page itself.
    ///
    /// Importing lives here (`i`, and the button on the page): it is something done to the library
    /// once, not a step of every ride. The page only asks for it — the library belongs to this screen,
    /// so the work and the answer stay here.
    ///
    /// Saving is answered the same way: the page asks, this screen writes the file and **shows what came
    /// back in a box** — both ways in (`s` and the page's own button) are the one call, so the answer
    /// cannot differ between them.
    fn settings_ui(&mut self, ui: &mut Ui) -> StartAction {
        let mut action = StartAction::None;
        let mut save = false;
        let mut import = false;
        let mut restore = false;
        let mut leave = false;
        // A box over the page takes the keys first — see `ui`.
        let busy = self.dialog.is_some();
        // And a text field with the keyboard focus owns the **letters** that would otherwise be
        // commands: an `s` typed into a path is an `s`, not a save. Escape is not gated — leaving the
        // page is what the key means with or without a field in focus.
        let typing = ui.ctx().text_edit_focused();
        if !busy {
            ui.input(|input| {
                if input.key_pressed(egui::Key::Escape) {
                    leave = true;
                }
                if !typing {
                    if input.key_pressed(egui::Key::S) {
                        save = true;
                    }
                    if input.key_pressed(egui::Key::I) {
                        import = true;
                    }
                    if input.key_pressed(egui::Key::Q) {
                        action = StartAction::Quit;
                    }
                }
            });
        }
        // What the page's save answered, as the box it is shown in. Collected inside the borrow of the page
        // and put up after it, because the page is borrowed from this screen (a `&mut self.settings`) while
        // `self.dialog` is to be set.
        let mut answered_save = None;
        {
            let Some(settings) = self.settings.as_mut() else {
                return action;
            };
            if save {
                answered_save = Some(settings.save());
            }
            match settings.ui(ui) {
                SettingsAction::Save => answered_save = Some(settings.save()),
                SettingsAction::Back => leave = true,
                SettingsAction::Quit => action = StartAction::Quit,
                SettingsAction::Import => import = true,
                SettingsAction::Restore => restore = true,
                SettingsAction::None => {}
            }
        }
        // The answer to a save is news, not a question: one button, and `enter`, `escape` or a click beside
        // it all read it. The path of the file is in it — that line used to be small print under the page's
        // buttons.
        if let Some((title, message)) = answered_save {
            self.dialog = Some((Dialog::notice(title, message), Ask::Nothing));
        }
        if import {
            self.import();
        }
        if restore {
            self.restore_shipped();
        }
        if leave {
            // What was saved is what the home screen runs with; what was not saved stays in the file as
            // it was, so leaving with changes pending costs nothing.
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
        self.config = config;
    }

    /// How many rows the picker of this kind lists.
    fn picker_len(&self, kind: Kind) -> usize {
        match kind {
            Kind::Real => self.library.routes.len(),
            // The two folder lists are two windows onto **one** folder: each counts its own kind of file,
            // which is what makes a workout a row of its own list and not a guest in the sessions'.
            Kind::Virtual | Kind::Workout => self.profiles.of_kind(kind.file_kind()).count(),
        }
    }

    /// The folder row a list row points at — the row of the folder that this list's row `list_row` shows, or
    /// `None` when the folder changed under the list (a file dropped or deleted while it was open).
    fn folder_route(&self, kind: Kind, list_row: usize) -> Option<&crate::profiles::VirtualRoute> {
        self.profiles.of_kind(kind.file_kind()).nth(list_row)
    }

    /// The folder's own index of a list row — for the two things that work on the **folder** rather than on one
    /// list: the editor, and the delete.
    fn folder_index(&self, kind: Kind, list_row: usize) -> Option<usize> {
        self.profiles
            .iter()
            .enumerate()
            .filter(|(_, route)| route.kind == kind.file_kind())
            .nth(list_row)
            .map(|(index, _)| index)
    }

    /// Where the cursor of a picker stands.
    fn cursor(&self, kind: Kind) -> usize {
        match kind {
            Kind::Real => self.file_cursor,
            Kind::Virtual => self.profile_cursor,
            Kind::Workout => self.workout_cursor,
        }
    }

    /// Put the cursor on a row of a picker, clamped: a list that jumps from the last row to the
    /// first makes a deliberate pick a coin toss.
    fn set_cursor(&mut self, kind: Kind, row: usize) {
        let row = row.min(self.picker_len(kind).saturating_sub(1));
        match kind {
            Kind::Real => self.file_cursor = row,
            Kind::Virtual => self.profile_cursor = row,
            Kind::Workout => self.workout_cursor = row,
        }
    }

    /// Move the cursor of a picker by `step`, clamped at both ends.
    fn move_cursor(&mut self, kind: Kind, step: isize) {
        let count = self.picker_len(kind);
        if count == 0 {
            return;
        }
        let next = (self.cursor(kind) as isize + step).clamp(0, count as isize - 1);
        self.set_cursor(kind, next as usize);
    }

    /// The file a row of the real-route picker points at.
    fn file_at(&self, row: usize) -> Option<&crate::library::RouteFile> {
        self.library.routes.get(row)
    }

    /// Open a picker on the row it should start on: the first readable file for the rider's own
    /// routes (never a row that cannot be ridden), the first session for the built-in ones.
    ///
    /// Reading the starting row here rather than while drawing means the list is not re-read from
    /// the top every frame, and "the picker opens on something rideable" is one line to check.
    fn open_picker(&mut self, kind: Kind) {
        match kind {
            Kind::Real => {
                // The list **is** the folder, so opening it is a read: a route file dropped in while the
                // app ran is a row without a restart.
                self.library = Library::load(&self.library.dir.clone(), &self.profile_cfg);
                self.file_cursor = self.library.first_usable().unwrap_or(0);
            }
            Kind::Virtual => {
                // Same rule for the sessions, and the reason the folder replaced one file read at start-up.
                self.profiles.reload();
                self.profile_cursor = 0;
            }
            Kind::Workout => {
                // …and the same read for the workouts: one folder, two lists.
                self.profiles.reload();
                self.workout_cursor = 0;
            }
        }
        self.picker = Some(kind);
    }

    /// Take the row the picker's cursor is on, and hand the home screen that route.
    ///
    /// The choice is recorded and the picker closes; the ride itself is only asked about when the
    /// rider says "start" — picking a route is not starting one.
    fn choose(&mut self, kind: Kind) {
        let row = self.cursor(kind);
        let picked = match kind {
            // A file that cannot be read is a row like any other, so picking it has to *say* why instead of
            // doing nothing: the row's own reason, which is the file's name and what is wrong with it.
            Kind::Virtual | Kind::Workout => self.folder_route(kind, row).map(|route| {
                // A workout first: a file is one or the other, and a `.erg` has no stretches to ride.
                if let Some(workout) = route.erg() {
                    return Ok(Choice::Workout(workout.clone()));
                }
                match route.session() {
                    Some(session) => Ok(Choice::Profile(session.clone())),
                    None => Err(route
                        .error
                        .clone()
                        .unwrap_or_else(|| format!("{} cannot be read", route.name))),
                }
            }),
            Kind::Real => self.file_at(row).map(|_| Ok(Choice::Library(row))),
        };
        match picked {
            Some(Ok(choice)) => self.take_route(choice),
            Some(Err(reason)) => self.complain(reason),
            None => self.complain(format!(
                "nothing to choose: no {} yet",
                match kind {
                    Kind::Real => "route",
                    Kind::Virtual => "session",
                    Kind::Workout => "workout",
                }
            )),
        }
    }

    /// Take a route over from the page that picked it and go back to the home screen with it.
    ///
    /// Every way to a route ends here — both pickers and the ride list — so that all three behave the
    /// same way, and so that the ride is begun in one place only: the home screen's amber button.
    ///
    /// It says nothing ("'chosen: Falkenstein ...' unter den Disconnect/Start-Buttons kann raus"): the
    /// route is written on the screen already, white with the triangle in front of it, and a status line
    /// that repeats the line above it is one line of noise — the foot is for what the *app* answered, not
    /// for what the rider just did. A stale line from before is cleared with it.
    fn take_route(&mut self, choice: Choice) {
        self.choice = Some(choice);
        self.picker = None;
        self.history = None;
        self.status = None;
        self.status_is_error = false;
    }

    /// What the rider picked, in the one line the home screen names it in.
    fn choice_summary(&self) -> String {
        match &self.choice {
            Some(Choice::Profile(profile)) => profile_line(profile),
            Some(Choice::Workout(workout)) => workout_line(workout),
            Some(Choice::Library(row)) => self.file_at(*row).map(file_line).unwrap_or_default(),
            Some(Choice::RideFile { name, .. }) => {
                format!("{name}  -  the track out of your rides")
            }
            None => "no route picked yet".to_string(),
        }
    }

    /// The **gradients** of what is picked, for the small picture the home screen draws in front of its name.
    ///
    /// The same shape, the same fixed axis and the same colours as the row's thumbnail it was picked from, and
    /// the same samples: a session is arithmetic, a file comes out of the cache the picker already filled. A
    /// **workout** has no gradients — it is load over time — and it is the caller that hands its prescription to
    /// the same drawing job instead ([`crate::ui::table::Thumb::Workout`]): no route, no gradients, and no
    /// second picture of a workout written here.
    fn chosen_grades(&mut self) -> Option<Vec<f64>> {
        enum Source {
            Grades(Vec<f64>),
            Path(PathBuf),
        }
        let source = match &self.choice {
            Some(Choice::Profile(profile)) => Source::Grades(crate::ui::profile::grades_over(
                profile.distance_m().max(1.0),
                crate::ui::profile::WIDE_COLUMNS,
                |distance| profile.grade_at(distance),
            )),
            Some(Choice::Library(row)) => Source::Path(self.library.routes.get(*row)?.path.clone()),
            Some(Choice::RideFile { path, .. }) => Source::Path(path.clone()),
            Some(Choice::Workout(_)) => return None,
            None => return None,
        };
        let grades = match source {
            Source::Grades(grades) => grades,
            Source::Path(path) => self.route_picture(&path),
        };
        if grades.is_empty() {
            return None;
        }
        Some(crate::ui::profile::decimate(
            &grades,
            crate::ui::profile::PREVIEW_COLUMNS,
        ))
    }

    /// What the view row says under its chips: which one the ride will use, and why it is not the chosen one
    /// when it is not.
    fn view_line(&self) -> String {
        let view = self.view();
        if self.is_workout() {
            // One view for a workout, and it is not a fallback: the line says what the ride *is* drawn as
            // instead of what it cannot be drawn as.
            return format!(
                "{} - a workout is a load over time, and this is the view that draws it: the ride's own \
                 power, heart rate and cadence, with the prescribed load dashed over them",
                View::Graph.label()
            );
        }
        if view != self.view {
            // The fallback, said plainly: it is either a route not picked yet or a route with no place.
            return match self.choice {
                None => format!(
                    "{} until a route is picked - the map needs one from a file",
                    view.label()
                ),
                Some(_) => format!(
                    "{} - a built-in session has no place behind it, so the map cannot be drawn",
                    view.label()
                ),
            };
        }
        match view {
            View::Map => "the route's own place, with the profile strip under it".to_string(),
            View::Line => {
                "the ride as one line: where the kilometres fall, where the finish is".to_string()
            }
            View::Arcade => {
                "a cabinet's floor of neon lines, a sign every five kilometres".to_string()
            }
            View::Glider => {
                "a side-scroller flown by the watts: over the target climbs, under it sinks"
                    .to_string()
            }
            View::Graph => {
                "the ride's own power, heart rate and cadence over time, the averaged watts drawn heaviest"
                    .to_string()
            }
        }
    }

    fn start(&mut self) -> StartAction {
        let Some(choice) = self.choice.clone() else {
            self.say(
                "pick a route first (r for real, v for virtual, h for your rides)".to_string(),
            );
            return StartAction::None;
        };
        if let Choice::Library(row) = choice {
            let Some(route) = self.file_at(row) else {
                // The library changed under the choice (a file was removed while the screen was up).
                self.choice = None;
                self.complain("the route is gone from the library".to_string());
                return StartAction::None;
            };
            if let Some(error) = &route.error {
                self.say(format!("cannot ride {}: unreadable ({error})", route.name));
                return StartAction::None;
            }
        }

        let resistance = self.resistance();
        let line = self.choice_line();
        // The log keeps the difficulty: the terminal has no slider to read it off, and "what was this ride
        // scaled with" is the one question the log line exists for. The screen's line does not repeat it —
        // the slider under the surface row *is* that value.
        println!("{line}, difficulty {:.2}", self.difficulty);
        let saved = self.save_feel();
        self.status = Some(match saved {
            Some(note) => format!("{line} - {note}"),
            None => line,
        });
        match choice {
            Choice::Profile(profile) => StartAction::Profile(profile, resistance),
            Choice::Workout(workout) => StartAction::Workout(workout, resistance),
            Choice::Library(row) => match self.file_at(row) {
                Some(route) => StartAction::Ride(route.path.clone(), resistance),
                None => StartAction::None,
            },
            // The ride's own track, out of the ride archive: a plain path, and the same ride the history
            // row stood for.
            Choice::RideFile { path, .. } => StartAction::Ride(path, resistance),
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
        // The view is a choice about the ride, but it is written for the same reason the surface is: a rider
        // who wants the floor and not the map wants it next time too.
        let view_changed = self.view != self.configured_view;
        if view_changed {
            values.push((
                "ui",
                "view",
                crate::config::Setting::Text(self.view.as_str().to_string()),
            ));
        }
        if values.is_empty() {
            return None;
        }
        match Config::set_values(&self.config_path, &values) {
            Ok(()) => {
                self.configured_difficulty = self.difficulty;
                self.configured_kind = self.kind;
                self.configured_view = self.view;
                let mut what: Vec<String> = vec![format!("difficulty {:.2}", self.difficulty)];
                if kind_changed {
                    what.push(format!("surface {}", self.kind.as_str()));
                }
                if view_changed {
                    what.push(format!("view {}", self.view.as_str()));
                }
                let note = format!("saved {} to the config", what.join(", "));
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

    /// Pull what the library lacks out of a directory the rider picks.
    ///
    /// It lives on the settings page now (the button there and `i`), because importing is something
    /// done to the library once rather than a step of every ride — but the library belongs to this
    /// screen, so the work and the answer are here and the page only asks for it.
    ///
    /// The **directory is the desktop's question now, not the config's**: it comes from the system's own
    /// dialog ([`crate::pick`]), which is why `[paths] import_dir` is gone — the rider picks the folder he
    /// keeps his routes in, and the portal remembers it for him. That call blocks until it is answered,
    /// which is also why it lives here on the start screen: nothing is pedalling while it is up.
    fn import(&mut self) {
        // A desktop without a file-dialog portal answers "nothing chosen" for a dialog it never showed —
        // and "the button did nothing" is the one report this project keeps out of its screens.
        if !crate::pick::portal_available() {
            let line = "no file dialog on this desktop: nothing to ask for a directory".to_string();
            println!("{line}");
            self.complain(line);
            return;
        }
        let Some(dir) = crate::pick::directory() else {
            // Closed without choosing one. Not an event, so nothing on the screen — but it is the answer to
            // "did that button do anything?", and that answer belongs in the terminal.
            println!("import: no directory chosen - nothing imported");
            return;
        };
        self.import_from(&dir);
    }

    /// Copy what the library lacks out of `dir`, and answer.
    fn import_from(&mut self, dir: &std::path::Path) {
        let summary = self.library.import(dir, &self.profile_cfg);
        // The real-route picker lands on what came in: the imports are the new rows.
        self.file_cursor = self.library.first_usable().unwrap_or(0);
        let line = summary.describe(dir);
        // The settings page counts the library it just filled: the count is its line, and it was read
        // before the files were there.
        if let Some(settings) = self.settings.as_mut() {
            settings.refresh_library_count();
        }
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

    /// The home screen's keys.
    ///
    /// `esc`/`q` ask to quit, `r`/`v` open a picker (real routes, virtual routes), `c`/`h` open the
    /// settings page and the ride list, and the digits, `+`/`-` and `enter` are about the ride that is
    /// about to begin — the same keys the ride view uses for the gears, because they mean the same
    /// thing here: how hard this is going to be.
    fn home_keys(&mut self, ui: &Ui) -> StartAction {
        let mut action = StartAction::None;
        let mut open_picker: Option<Kind> = None;
        let mut open_settings = false;
        let mut open_history = false;
        let mut toggle_connection = false;
        let mut refused_for_workout = false;
        ui.input(|input| {
            if input.key_pressed(egui::Key::Escape) || input.key_pressed(egui::Key::Q) {
                action = StartAction::Quit;
            }
            if input.key_pressed(egui::Key::R) {
                open_picker = Some(Kind::Real);
            }
            if input.key_pressed(egui::Key::V) {
                open_picker = Some(Kind::Virtual);
            }
            // `w` for the **workouts**: the folder's other list. A key of its own and not a page inside the
            // sessions' list, because a rider who wants to hold a prescribed load is not looking for a road.
            if input.key_pressed(egui::Key::W) {
                open_picker = Some(Kind::Workout);
            }
            if input.key_pressed(egui::Key::C) {
                open_settings = true;
            }
            if input.key_pressed(egui::Key::H) {
                open_history = true;
            }
            // The hardware is woken by the rider, not by a highlight on a row: this is the key of that
            // decision ("damit ich bestimmen kann, wann die Geräte verbunden werden sollen"). `o`, not
            // `k`: `k` reads the list in a picker, and one key with two meanings on two pages of the same
            // screen is how a rider gets it wrong.
            if input.key_pressed(egui::Key::O) {
                toggle_connection = true;
            }
            // The surface and the difficulty are things a **road** has. A workout's trainer is asked for a
            // power rather than a slope, so neither has anything to act on there: the keys are refused, and
            // the status line says why — a key that does nothing looks broken.
            let mut surface_key: Option<SurfaceKind> = None;
            for (index, kind) in SurfaceKind::ALL.iter().enumerate() {
                if let Some((key, _)) = SURFACE_KEYS.get(index)
                    && input.key_pressed(*key)
                {
                    surface_key = Some(*kind);
                }
            }
            // The same keys the ride view uses for the gears, because they mean the
            // same thing here: how hard this is going to be.
            let difficulty_step =
                if input.key_pressed(egui::Key::Plus) || input.key_pressed(egui::Key::Equals) {
                    Some(1)
                } else if input.key_pressed(egui::Key::Minus) {
                    Some(-1)
                } else {
                    None
                };
            if self.is_workout() {
                refused_for_workout = surface_key.is_some() || difficulty_step.is_some();
            } else {
                if let Some(kind) = surface_key {
                    self.kind = kind;
                }
                if let Some(step) = difficulty_step {
                    self.difficulty = crate::config::stepped_difficulty(self.difficulty, step);
                }
            }
            if input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space) {
                // Whatever is picked: a built-in session or a file of the rider's. Either way it is
                // asked about first, and nothing picked is not a ride.
                //
                // And only when the hardware is really in: a ride started on a session that is over is the
                // trap this whole page exists to prevent ("trotzdem gestartet ... keine Fahrt möglich").
                // The key says why in the log rather than swallowing the press.
                if self.choice.is_some() {
                    if self.connect.as_ref().is_some_and(Connect::ready) {
                        action = self.start_asked();
                    } else {
                        self.say("not ready yet - Connect first".into());
                        println!("start refused: the hardware is not in yet");
                    }
                }
            }
        });
        if refused_for_workout {
            self.say(
                "a workout asks the trainer for a power, not a slope - the surface and the difficulty have \
                 nothing to act on"
                    .into(),
            );
        }
        if let Some(kind) = open_picker {
            self.open_picker(kind);
        }
        if open_history {
            self.open_history();
        }
        if toggle_connection {
            self.toggle_connection();
        }
        if open_settings {
            self.settings = Some(SettingsScreen::new(&self.config, &self.config_path));
        }
        action
    }

    /// The picker's keys: up/down (or `j`/`k`) read the list, `enter` takes the row the cursor is on
    /// and goes back to the home screen with it, and `esc` goes back without taking anything.
    ///
    /// The keys belong to the page that is up: a picker that kept `r`/`c`/`h` alive would open a
    /// second page on top of itself.
    fn picker_keys(&mut self, ui: &Ui, kind: Kind) -> StartAction {
        let mut back = false;
        let mut choose = false;
        let mut new = false;
        let mut edit = false;
        let mut delete = false;
        ui.input(|input| {
            if input.key_pressed(egui::Key::Escape) {
                back = true;
            }
            if input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::J) {
                self.move_cursor(kind, 1);
            }
            if input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::K) {
                self.move_cursor(kind, -1);
            }
            if input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space) {
                choose = true;
            }
            // The editor's keys, on the pages that list what it makes: `n` makes a route, and `e`/`d` change or
            // drop the row under the marker. The **workouts'** list takes `d` alone — a workout is not a route
            // with stretches in it, so `e`/`n` would open a page with nothing on it (see [`Kind::edit`]).
            if kind.edits() {
                if input.key_pressed(egui::Key::N) {
                    new = true;
                }
                if input.key_pressed(egui::Key::E) {
                    edit = true;
                }
            }
            // …and `d` alone on the workouts' list: dropping a file is dropping a file, whatever it holds.
            if (kind.edits() || kind == Kind::Workout) && input.key_pressed(egui::Key::D) {
                delete = true;
            }
        });
        if choose {
            if self.picker_len(kind) > 0 {
                self.choose(kind);
            } else {
                self.say(format!("nothing to choose: no {} yet", kind.title()));
            }
        } else if back {
            self.picker = None;
        }
        if new {
            self.open_editor(None);
        }
        if edit {
            let row = self.cursor(kind);
            self.open_editor(Some(row));
        }
        if delete {
            self.ask_delete(kind, self.cursor(kind));
        }
        StartAction::None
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

        // The connection is driven from here: the scan, the FTMS handshake and every reconnect only
        // move while `poll` is called, and this screen is the one holding the session now.
        self.poll_connection();
        // …and the fan's row, from wherever its worker has got to.
        if let Some(connect) = self.connect.as_mut() {
            connect.set_fan(self.fan.as_ref());
        }
        if self.connect.as_ref().is_some_and(Connect::animating) {
            // The ticks fade in and out, and nothing else on this screen repaints by itself.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }

        // A box over the screen answers its own keys — taken out of the input *before* the screen behind
        // is drawn, so that one `escape` cannot both dismiss the box and quit the app.
        let answered = self
            .dialog
            .as_ref()
            .map(|(dialog, _)| dialog.keys(ui.ctx()))
            .unwrap_or(DialogAction::None);

        // Which page is up — exactly one, and a picker is never open beside the settings page or the
        // ride list. The box below belongs to all of them: a question asked on any page has to be
        // drawn over it and answered before that page acts again.
        //
        // Every page here keeps the same distance from the window's edges: the home screen and the
        // picker are padded here, the settings page and the ride list pad themselves. The background
        // above stays full bleed on purpose — the padding is about what is *laid out*, not about the
        // plate the screen paints.
        let mut action = if self.editor.is_some() {
            self.editor_ui(ui)
        } else {
            match self.picker {
                // A picker is a page like the others: the app's own style, then the page's padding. Without
                // it the list's controls (a scroll bar, a field, a separator) were egui's defaults while the
                // same controls on the settings page wore the app's navy — the one page that looked foreign.
                Some(kind) => crate::ui::style::scoped(ui, crate::ui::style::ROOT_PT, |ui| {
                    crate::ui::style::padded(ui, |ui| self.picker_ui(ui, kind))
                }),
                None if self.settings.is_some() => self.settings_ui(ui),
                None if self.history.is_some() => self.history_ui(ui),
                // The home screen is a page like the others: the app's own style, then the page's padding.
                // Its chips and buttons set their own colours, but the slider and the fields beside them
                // were egui's defaults — the last page that looked foreign.
                None => crate::ui::style::scoped(ui, crate::ui::style::ROOT_PT, |ui| {
                    crate::ui::style::padded(ui, |ui| self.home_ui(ui))
                }),
            }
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
                Ask::Delete { sidecar, what } => self.delete_ride(&sidecar, &what),
                Ask::DeleteRoute { path, name } => self.delete_route(&path, &name),
                // The row says *Uploading* from the moment the answer is yes, before the worker has said
                // anything: the round trip to Strava is seconds long, and a button that kept offering
                // itself would be pressed twice.
                Ask::Upload { job } => {
                    if let crate::strava::Job::Upload { sidecar, .. } = &job {
                        self.uploading(sidecar, true);
                    }
                    action = StartAction::Strava(job);
                }
                Ask::Authorize => {
                    action = StartAction::Strava(crate::strava::Job::Authorize {
                        client: crate::strava::Client::from_config(&self.config),
                    });
                }
                Ask::DiscardDraft => self.close_editor(),
                Ask::Nothing => {}
            }
        }
        action
    }

    /// The home screen: what this app is, what was picked, and every way on from here.
    ///
    /// It is the screen the window opens on, and it is shaped like the front end of a session: the three
    /// ways to a route (the two pickers, and the ride list — a route already ridden is a route the rider
    /// can pick up again), what was picked under them, the surface — and, in the foot, the one amber button
    /// that begins the ride beside the page this screen edits its constants on and the way out of the app.
    /// Nothing here rides anything by being highlighted: a ride is a route **picked** on a picker and then
    /// started on purpose, which is why "Start ride" waits until something is picked.
    /// The route editor, drawn: the page, its keys, and what happens to what it designed.
    ///
    /// The keys are read here rather than in the page for the reason the settings page's are: a text field
    /// with the focus owns the letters (`s` typed into a name is an `s`), while `escape` means the same with
    /// or without one.
    fn editor_ui(&mut self, ui: &mut Ui) -> StartAction {
        let mut save = false;
        let mut leave = false;
        let mut undo = false;
        let busy = self.dialog.is_some();
        let typing = ui.ctx().text_edit_focused();
        if !busy {
            // `escape` is **taken out** of the frame, not merely read: the box this key can raise is drawn in
            // this same frame, and nothing else in it should act on a key the page has already answered. A
            // guard, not a repair — egui decides whether a modal is topmost from the *previous* frame, so a box
            // raised right now does not see this `escape` anyway, and that is a detail of the modal layer this
            // page should not have to lean on.
            ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                    leave = true;
                }
                if !typing && input.key_pressed(egui::Key::S) {
                    save = true;
                }
                // What the page drew can be taken back — a field with the focus keeps its own undo, which is
                // the one a rider means while the caret is in it.
                if !typing
                    && input.key_pressed(egui::Key::Z)
                    && (input.modifiers.ctrl || input.modifiers.command)
                {
                    undo = true;
                }
            });
        }
        if let (true, Some(editor)) = (undo, self.editor.as_mut()) {
            editor.undo();
        }
        let page = match self.editor.as_mut() {
            Some(editor) => editor.ui(ui, &self.config),
            None => crate::ui::editor::EditorAction::None,
        };
        if leave || page == crate::ui::editor::EditorAction::Back {
            // The page is the one place in the app where a keystroke throws work away, and `esc` sits a hand's
            // width from the button beside it. A draft that was changed is asked about; a page that was only
            // looked at leaves without a question.
            if self.editor.as_ref().is_some_and(|editor| editor.changed()) {
                self.ask_discard();
            } else {
                self.close_editor();
            }
            return StartAction::None;
        }
        if save || page == crate::ui::editor::EditorAction::Save {
            self.save_draft();
        }
        StartAction::None
    }

    /// Close the editor and go back to the list it was opened from — the routes it makes are what that list
    /// shows, so that is where a rider wants to be either way.
    fn close_editor(&mut self) {
        self.editor = None;
        self.open_picker(Kind::Virtual);
    }

    /// Ask before a changed draft is dropped — the answer to the one thing on the page that cannot be taken
    /// back.
    ///
    /// The words name the route when it has a name: the rider is looking at the page, so the route is not what
    /// he needs telling, and a draft that never got a name is named as what it is. Nothing else is said — a
    /// rider who has already decided does not want a paragraph.
    fn ask_discard(&mut self) {
        let name = self
            .editor
            .as_ref()
            .map(|editor| editor.draft().name.trim().to_string())
            .unwrap_or_default();
        let message = if name.is_empty() {
            "This route is not saved.".to_string()
        } else {
            format!("\"{name}\" is not saved.")
        };
        self.dialog = Some((
            Dialog::question("Discard changes?", message, "Discard", "Keep editing"),
            Ask::DiscardDraft,
        ));
    }

    /// Design → file: the draft becomes a route the book writes, and the answer is the box a save earns.
    ///
    /// A draft that is not a route yet (no name, no stretch) is a **line in the foot** and not a box: nothing
    /// was asked, nothing happened, and the fields are still there to fix. The file's path is in the box,
    /// because that is the one thing a rider cannot see on the page.
    fn save_draft(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let profile = editor.draft().profile();
        let target = editor.source().map(|path| path.to_path_buf());
        let profile = match profile {
            Ok(profile) => profile,
            Err(problem) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.refuse(problem);
                }
                return;
            }
        };
        match self.profiles.save(&profile, target.as_deref()) {
            Ok(path) => {
                let name = profile.name.clone();
                self.close_editor();
                self.dialog = Some((
                    Dialog::notice("Route saved", format!("{name}\n\n{}", path.display())),
                    Ask::Nothing,
                ));
            }
            Err(err) => {
                if let Some(editor) = self.editor.as_mut() {
                    editor.refuse(format!("{err:#}"));
                }
            }
        }
    }

    /// Ask before a file is deleted: the file **is** the route (or the workout), and a wing is no place to read
    /// that.
    ///
    /// Asked even for a file that cannot be read — that is exactly the row a rider wants to drop, and the
    /// question is the only place it can happen.
    fn ask_delete(&mut self, kind: Kind, list_row: usize) {
        let Some(route) = self.folder_route(kind, list_row) else {
            return;
        };
        let name = route.name.clone();
        let path = route.path.clone();
        self.dialog = Some((
            Dialog::question(
                "Delete route",
                format!(
                    "Delete \"{name}\"?\n\nThe file {} will be gone.",
                    path.display()
                ),
                "Delete",
                "Keep",
            ),
            Ask::DeleteRoute { path, name },
        ));
    }

    /// Put the shipped routes back that are missing, and say how many — news, not a question.
    fn restore_shipped(&mut self) {
        let answer = match self.profiles.restore_shipped() {
            Ok(0) => Some((
                "Shipped files",
                "Nothing was missing — everything that comes with the app is there.".to_string(),
            )),
            Ok(1) => Some(("File restored", "1 file written back.".to_string())),
            Ok(written) => Some(("Files restored", format!("{written} files written back."))),
            Err(err) => Some(("Files not restored", format!("{err:#}"))),
        };
        if let Some((title, message)) = answer {
            self.dialog = Some((Dialog::notice(title, message), Ask::Nothing));
        }
    }

    /// Delete a file of the folder, as asked and confirmed — and say what happened in a box, like a save.
    fn delete_route(&mut self, path: &std::path::Path, name: &str) {
        match self.profiles.remove(path) {
            Ok(()) => {
                // The list is one row shorter: keep the picker on the list the delete came from, with its
                // marker on a row that still exists.
                let kind = self.picker.unwrap_or(Kind::Virtual);
                self.set_cursor(kind, self.cursor(kind));
                self.dialog = Some((
                    Dialog::notice("File deleted", format!("{name}\n\n{}", path.display())),
                    Ask::Nothing,
                ));
            }
            Err(err) => {
                self.dialog = Some((
                    Dialog::notice("File not deleted", format!("{name}\n\n{err:#}")),
                    Ask::Nothing,
                ));
            }
        }
    }

    /// Open the editor: on a new route, or on the row of the picker the cursor stands on.
    /// Open the editor: a **new** route, or the row of the open picker's list the rider pointed at.
    ///
    /// The row is the **list's** own, and it is translated into the folder's order here — the one place that
    /// knows both — because the two are no longer the same once the folder holds two kinds of file. A caller
    /// that did its own arithmetic would be a second place able to get it wrong.
    fn open_editor(&mut self, list_row: Option<usize>) {
        match list_row {
            None => self.editor = Some(crate::ui::editor::EditorScreen::new_route()),
            Some(list_row) => {
                let kind = self.picker.unwrap_or(Kind::Virtual);
                let Some(index) = self.folder_index(kind, list_row) else {
                    return;
                };
                let Some(route) = self.profiles.get(index) else {
                    return;
                };
                // A file that cannot be read has no stretches to show in the editor — the reason it is in the
                // list in the fault colour is the only thing there is to say about it.
                if let Some(error) = route.error.clone() {
                    self.complain(error);
                    return;
                }
                // A workout is not a route with stretches in it: it came from another platform in its own
                // format, and the editor has nothing to say about it. Said plainly rather than opening an
                // empty editor over it.
                if route.erg().is_some() {
                    self.complain(format!(
                        "{} is a workout from another program - the editor draws routes, not workouts",
                        route.name
                    ));
                    return;
                }
                self.editor = Some(crate::ui::editor::EditorScreen::edit(route));
            }
        }
    }

    fn home_ui(&mut self, ui: &mut Ui) -> StartAction {
        // A box over the screen takes the keys first — see `ui` — and the rest of them (`r`, `v`, `c`,
        // `h`, the surface, the difficulty) would act behind it, so the screen does not read any while
        // it is up.
        let mut action = if self.dialog.is_some() {
            StartAction::None
        } else {
            self.home_keys(ui)
        };
        let scale = self.scale;

        // What the screen says about itself lives in the bottom-left corner, and its strip is reserved
        // **before** the content is laid out — so it is the content that gives way, not the corner that
        // moves. Every page of this screen keeps its controls and its lines there, through one function:
        // the page's action beside the way out, and the keys under them.
        let can_start = self.choice.is_some();
        // Whether the hardware is in, decided before the foot's closure borrows the screen: the marker
        // sits **with** the Start button, so "everything is connected" and "press start" are one glance
        // instead of two ("den Start-Button hervorheben").
        let hardware = self.connect.as_ref().map(Connect::ready);
        // What the Connect button does right now, decided before the foot's closure borrows the screen.
        let connect_label = if self.session.is_some() {
            "Disconnect"
        } else {
            "Connect"
        };
        let status = self
            .status
            .as_deref()
            .map(|text| (text, self.status_is_error));
        let (start_clicked, config_clicked, quit_clicked) =
            crate::ui::style::foot_panel(ui, FOOT_ID, &mut self.foot_height, |ui| {
                let mut start = false;
                let mut config = false;
                let mut quit = false;
                ui.horizontal(|ui| {
                    // Left to right, in the order a rider acts on this screen: **Connect** wakes the
                    // hardware, the **status** says what came of it, and the ride itself comes last —
                    // drawn only when the hardware is really in. A Start button standing there while the
                    // trainer is missing invites a ride that cannot happen ("trotzdem gestartet ... keine
                    // Fahrt möglich"), and a button that leads nowhere is worse than no button.
                    //
                    // **Connect itself is no longer here**: it stands in the connection column on the
                    // right, under the rows it opens ("Startseite: verschiebe den Connect Button (und
                    // die dazugehörigen Info-Anzeigen) in die rechte Spalte unter die Geräte-Infos").
                    // The foot keeps what belongs to the *page* — the ride it starts, the settings, the
                    // way out, and the line about the last answer.
                    // The way out of the app and the page this screen edits its own constants on stand at
                    // the **left** end of the strip, and the ride itself at the right — where the eye
                    // arrives after reading the form ("Quit | Config ..... Start ride"). Reading left to
                    // right, which is the order a rider acts in here: nothing to quit with first, the
                    // settings beside it, and the ride the page is about at the far end. The two of the
                    // app keep [`FOOT_GAP_PT`] between them, so the way out is not read as part of the
                    // settings page beside it.
                    quit = crate::ui::style::shortcut(
                        crate::ui::style::button_with_icon(
                            ui,
                            crate::ui::style::Variant::Outline,
                            crate::ui::icons::QUIT,
                            "Quit",
                            CONTROL_PT * scale,
                        ),
                        "esc",
                        scale,
                    )
                    .clicked();
                    ui.add_space(FOOT_GAP_PT * scale);
                    config = crate::ui::style::shortcut(
                        crate::ui::style::button_with_icon(
                            ui,
                            crate::ui::style::Variant::Outline,
                            crate::ui::icons::CONFIG,
                            "Config",
                            CONTROL_PT * scale,
                        ),
                        "c",
                        scale,
                    )
                    .clicked();
                    // The ride itself is pinned to the **right** end: a right-to-left layout puts the
                    // first widget it is given there.
                    if hardware == Some(true) {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // The one amber button of the screen, and it waits until a route is picked
                            // too: a ride that begins because a highlight was on a row is a ride nobody
                            // chose.
                            start = crate::ui::style::shortcut(
                                crate::ui::style::action_button_with_icon(
                                    ui,
                                    can_start,
                                    crate::ui::icons::RIDE,
                                    "Start ride",
                                    scale,
                                ),
                                "Enter",
                                scale,
                            )
                            .clicked();
                        });
                    }
                });
                ui.add_space(4.0);
                foot_status(ui, status, scale);
                (start, config, quit)
            });
        // The button takes the same path as the key, so a route that cannot be read says why instead of
        // closing the screen.
        if start_clicked && can_start {
            action = self.start_asked();
        }
        if config_clicked {
            self.settings = Some(SettingsScreen::new(&self.config, &self.config_path));
        }
        if quit_clicked {
            action = StartAction::Quit;
        }

        // The hardware gets a column of its own on the right ("die Position der Verbindungsinfo ist noch
        // nicht richtig"): it is the app's *state*, not part of the form the ride is set up in, so it
        // stands beside the centred block instead of inside it. Reserved before the content, so the
        // content gives way rather than the column landing on it.
        let live = self.connected();
        // The mark is taken **before** the panel borrows the screen: the texture handle is what the column
        // draws, and `take_logo` needs the screen for the one call that uploads it.
        let logo = self.take_logo(ui.ctx());
        // A connection that has been asked for and has not arrived yet: the column says so with a spinner
        // rather than standing still for the seconds a scan of the trainer takes.
        let busy = self.session.is_some() && !hardware.unwrap_or(false);
        let mut connect_clicked = false;
        if let Some(connect) = self.connect.as_mut() {
            egui::Panel::right(CONNECT_PANEL_ID)
                .resizable(false)
                .exact_size(CONNECT_W * scale)
                .frame(egui::Frame::new())
                .show(ui, |ui| {
                    // The app's mark stands **over the connection column**, not over the form (his finding
                    // on a Mac with a small monitor: the head was the tallest row the form had to give
                    // away, and the column is where the eye already is when it asks who is connected). It
                    // keeps the column's own padding, so the picture lines up with the rows under it.
                    crate::ui::style::padded(ui, |ui| {
                        ui.vertical_centered(|ui| match &logo {
                            Some(art) => {
                                let shape = art.size_vec2();
                                let height = crate::ui::logo::LOGO_PT * scale;
                                let size = egui::vec2(shape.x / shape.y * height, height);
                                ui.add(egui::Image::new(art).fit_to_exact_size(size));
                            }
                            // A picture that will not decode: the printed name, as it was in the head.
                            None => {
                                ui.label(
                                    RichText::new("rustbike")
                                        .size(HOME_TITLE_PT * scale)
                                        .strong(),
                                );
                            }
                        });
                    });
                    // Air under it, so the connection does not read as the picture's caption.
                    ui.add_space(LOGO_GAP_PT * scale);
                    connect.ui(ui, scale, busy);
                    // What came of it, and the button that asked: the same pair that used to stand in
                    // the foot beside *Start ride*, in the column it is about — the hardware is the
                    // app's state, and its switch belongs with it ("verschiebe den Connect Button und
                    // die dazugehörigen Info-Anzeigen in die rechte Spalte unter die Geräte-Infos").
                    if hardware == Some(true) {
                        crate::ui::style::padded(ui, |ui| {
                            ui.horizontal(|ui| {
                                crate::ui::style::tick_marker(
                                    ui,
                                    15.0 * scale,
                                    crate::ui::style::OK,
                                );
                                ui.label(
                                    RichText::new("ready")
                                        .size(BODY_PT * scale)
                                        .color(Color32::WHITE),
                                );
                            });
                        });
                    }
                    if !live {
                        // The line under the rows keeps **the page's own padding**, like the rows above it
                        // ("der Text steht zu nah an der linken Linie - füge das padding hinzu"): flush
                        // against the panel's edge it reads as if it had fallen out of the layout, and the
                        // same inset is what makes it read as part of the column. The air above it comes on
                        // top of that inset, so the comment is not glued to the last row it is about
                        // ("gleich noch einen Abstand nach oben"). Since the button moved in under it, the
                        // line no longer has to point at it ("press Connect") — it names the state, and the
                        // button is right below.
                        crate::ui::style::padded(ui, |ui| {
                            ui.add_space(CONNECT_NOTE_GAP * scale);
                            ui.label(
                                RichText::new("nothing connected yet")
                                    .size(BODY_PT * scale)
                                    .weak(),
                            );
                        });
                    }
                    // The button last, so it stands under everything it reports: a column that grows a
                    // row keeps its switch where the eye leaves it.
                    crate::ui::style::padded(ui, |ui| {
                        ui.add_space(CONNECT_NOTE_GAP * scale);
                        // `Secondary`, not `Outline`: Connect is an action, not the way out of a screen —
                        // and in this app the outline is what a *link* looks like ("Button als Button
                        // darstellen").
                        // The mark changes with the name it answers to: the Bluetooth sign for
                        // *Connect*, the same sign struck through for *Disconnect*.
                        let mark = if live {
                            crate::ui::icons::DISCONNECT
                        } else {
                            crate::ui::icons::CONNECT
                        };
                        connect_clicked = crate::ui::style::shortcut(
                            crate::ui::style::button_with_icon(
                                ui,
                                crate::ui::style::Variant::Secondary,
                                mark,
                                connect_label,
                                CONTROL_PT * scale,
                            ),
                            "o",
                            scale,
                        )
                        .clicked();
                    });
                });
        }
        if connect_clicked {
            self.toggle_connection();
        }

        // The content scrolls, because a window can be small: what does not fit is reachable, instead of
        // running under the corner the lines live in. The mark is **not** here any more — it heads the
        // connection column on the right, which left this column its full height for the form.
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add_space(20.0 * scale);

                // --- the route -------------------------------------------------------
                // One button per way to a route, and what was picked from them. The two pickers are the
                // screen's own front doors and hand the choice back here; the ride list is the third way,
                // because a route that has been ridden is a route the rider can pick up again.
                crate::ui::style::section_label(ui, "ROUTE", scale);
                let picked = self.choice.is_some();
                let summary = self.choice_summary();
                if picked {
                    // What is about to be ridden is the answer this whole screen is for, so it is the one
                    // line in white — and in front of it **its own picture**, the same one the route's row in
                    // the picker carries, drawn by the same job the rows use: a name says which route, the
                    // picture says what it is. A route brings its gradients, a **workout its prescription** —
                    // the same filled shape the strip under the ride draws. The triangle is the fallback for
                    // the one thing with no picture at all.
                    // The app's amber, the colour a chosen chip is filled with: "this is the one" is one
                    // colour on the whole screen.
                    let marker_colour = crate::ui::style::AMBER;
                    let grades = self.chosen_grades();
                    let picture = match (grades.as_deref(), &self.choice) {
                        (Some(grades), _) => Some(crate::ui::table::Thumb::Grades(grades)),
                        (None, Some(Choice::Workout(workout))) => {
                            Some(crate::ui::table::Thumb::Workout(workout))
                        }
                        _ => None,
                    }
                    .filter(|picture| !picture.is_empty());
                    ui.horizontal(|ui| {
                        match &picture {
                            Some(picture) => {
                                let size = crate::ui::profile::PREVIEW * scale;
                                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                                picture.draw(
                                    &ui.painter_at(rect),
                                    rect,
                                    self.config.profile.steep_max_pct,
                                );
                            }
                            None => route_marker(ui, BODY_PT * scale, marker_colour),
                        }
                        ui.label(
                            RichText::new(summary)
                                .size(BODY_PT * scale)
                                .color(Color32::WHITE),
                        );
                    });
                } else {
                    ui.label(RichText::new(summary).size(BODY_PT * scale).weak());
                }
                // Room between the route and the buttons that change it: the picture made the line taller, and
                // a row of buttons directly under it reads as part of it.
                ui.add_space(14.0 * scale);
                let mut open: Option<Kind> = None;
                let mut open_history = false;
                ui.horizontal(|ui| {
                    for kind in [Kind::Real, Kind::Virtual, Kind::Workout] {
                        // The label is the kind of route; the key that opens it is in the tooltip — the
                        // wording is [`Kind::key`]'s, so a label and its key cannot drift apart.
                        if crate::ui::style::shortcut(
                            crate::ui::style::button_with_icon(
                                ui,
                                crate::ui::style::Variant::Secondary,
                                kind.icon(),
                                kind.title(),
                                CONTROL_PT * scale,
                            ),
                            kind.key(),
                            scale,
                        )
                        .clicked()
                        {
                            open = Some(kind);
                        }
                    }
                    open_history = crate::ui::style::shortcut(
                        crate::ui::style::button_with_icon(
                            ui,
                            crate::ui::style::Variant::Secondary,
                            crate::ui::icons::HISTORY,
                            "History",
                            CONTROL_PT * scale,
                        ),
                        "h",
                        scale,
                    )
                    .clicked();
                });
                if open_history {
                    self.open_history();
                }
                if let Some(kind) = open {
                    self.open_picker(kind);
                }

                ui.add_space(10.0 * scale);
                ui.separator();

                // --- the surface -----------------------------------------------------
                // The same three choices as everywhere else, in the same order, each named plainly: the keys
                // are in the foot line, where every other key of the screen is.
                //
                // Switched off on a workout: its trainer is sent a **power**, not a slope, so the surface is
                // not part of that ride at all (it only enters the modelled speed). Shown and disabled with
                // the reason, like the map chip on a session — a choice that comes and goes with another one
                // is a choice the rider has to go looking for.
                let workout = self.is_workout();
                crate::ui::style::section_label(ui, "SURFACE", scale);
                let mut picked_surface: Option<SurfaceKind> = None;
                ui.add_enabled_ui(!workout, |ui| {
                    crate::ui::style::choice_row(ui, |ui| {
                        for (index, kind) in SurfaceKind::ALL.iter().enumerate() {
                            // The name alone on the button — a digit on every one is a second place to read
                            // the same thing — and the key it answers to in its tooltip, which is the one
                            // place a rider can find it at all now that the foot's keys line is gone. The
                            // pictogram says which surface it is before the word is read, and it wears the
                            // ink of its button.
                            let response = crate::ui::style::choice(
                                ui,
                                *kind == self.kind,
                                crate::ui::icons::surface(*kind),
                                kind.as_str(),
                            );
                            let response = match SURFACE_KEYS.get(index) {
                                Some((_, key)) => crate::ui::style::shortcut(response, key, scale),
                                None => response,
                            };
                            if response.clicked() {
                                picked_surface = Some(*kind);
                            }
                        }
                    });
                });
                if let Some(kind) = picked_surface {
                    self.kind = kind;
                }
                ui.add_space(2.0);
                ui.label(
                    RichText::new(self.choice_line())
                        .size(crate::ui::style::HINT_PT * scale)
                        .weak(),
                );

                ui.add_space(10.0 * scale);
                ui.separator();

                // --- the difficulty --------------------------------------------------
                // A slider rather than two buttons: it shows the value it changes *and* where in its range the
                // rider stands, which is the question this row answers ("is this ride harder than the file
                // says, and by how much"). It edits the same field the `+`/`-` keys do, so both keep working,
                // and it is drawn under the app's own control style — the same slider the settings page has.
                crate::ui::style::section_label(ui, "DIFFICULTY", scale);
                let mut difficulty = self.difficulty;
                let (least, most) = crate::config::DIFFICULTY_RANGE;
                // Drawn as the **settings page draws its slider** — the same body size, the same control height
                // for the rail and the same padding on the value beside it — because that is the row he said
                // fits ("siehe config ... dort passt es"). Only the width is this page's own.
                //
                // On a workout it is switched off: the difficulty scales a *gradient*, and a workout has none
                // — the load is the file's own. The reason stands on it as a tooltip, because a row that is
                // greyed out with no explanation is a row the rider will think is broken.
                let slider = ui.add_enabled_ui(!workout, |ui| {
                    crate::ui::style::scoped(ui, crate::ui::style::ROOT_PT, |ui| {
                        // Wider than egui's default 100 px: the row has nothing else in it, and 0.10…3.00 in
                        // steps of 0.05 is 58 positions — on a hundred pixels a step is under two, and a slider
                        // the rider cannot land on a step with is a slider that changes the value by accident.
                        ui.spacing_mut().slider_width = 220.0;
                        let response = ui.add(
                            egui::Slider::new(&mut difficulty, least..=most)
                                .step_by(crate::config::DIFFICULTY_STEP)
                                .fixed_decimals(2)
                                .suffix(" x"),
                        );
                        let _ = crate::ui::style::tip(
                            response,
                            "what the ride costs: the route's gradient, scaled - 1.00 rides the route as it is \
                             written, and +/- step it by 0.05",
                            crate::ui::style::TIP_PT * scale,
                        );
                    });
                });
                if workout {
                    let _ = crate::ui::style::tip(
                        slider.response,
                        "a workout prescribes the load itself - there is no gradient to scale",
                        crate::ui::style::TIP_PT * scale,
                    );
                }
                if (difficulty - self.difficulty).abs() > 1e-9 {
                    self.difficulty = difficulty;
                }

                ui.add_space(10.0 * scale);
                ui.separator();

                // --- the view --------------------------------------------------------
                // What the ride will look like, chosen here because it is a decision about *this* ride: a
                // climb wants the profile and the map, a long flat wants the floor rushing under it. The map
                // needs a place behind the route, so it is the one choice a built-in session cannot offer —
                // shown and disabled with the reason, rather than hidden (a choice that comes and goes with
                // another one is a choice the rider has to go looking for).
                crate::ui::style::section_label(ui, "VIEW", scale);
                let has_place = self.has_place();
                let workout = self.is_workout();
                let mut picked_view: Option<View> = None;
                crate::ui::style::choice_row(ui, |ui| {
                    for view in View::ALL {
                        let available = view.reachable(has_place, workout);
                        let chosen = view == self.view();
                        let response = ui.add_enabled_ui(available, |ui| {
                            crate::ui::style::choice(
                                ui,
                                chosen,
                                crate::ui::icons::view(view),
                                view.label(),
                            )
                        });
                        if !available {
                            // One disabled chip, two reasons — and the reason is the whole point of showing
                            // it rather than hiding it.
                            let reason = if workout {
                                "a workout is a load over time - the graph is the view it has"
                            } else {
                                "a route from a file only - a built-in session has no place to draw"
                            };
                            // The same tooltip shape the app's keys use — one look for every tooltip.
                            let _ = crate::ui::style::tip(
                                response.inner.clone(),
                                reason,
                                crate::ui::style::TIP_PT * scale,
                            );
                        } else if response.inner.clicked() {
                            picked_view = Some(view);
                        }
                    }
                });
                if let Some(view) = picked_view {
                    self.view = view;
                    // The screen owns the config, and the ride is built from it: one place, no second copy.
                    self.config.ui.view = view;
                }
                ui.add_space(2.0);
                ui.label(
                    RichText::new(self.view_line())
                        .size(crate::ui::style::HINT_PT * scale)
                        .weak(),
                );
            });

        action
    }

    /// The picker: one list of routes to choose from — the rider's own files, or the built-in
    /// sessions — and the way back to the home screen with or without a pick.
    ///
    /// It takes the *place* of the home screen rather than sitting beside it, which is what turns
    /// "choose a route" into an errand the rider comes back from and the home screen into the one
    /// place a ride is started from.
    fn picker_ui(&mut self, ui: &mut Ui, kind: Kind) -> StartAction {
        // A box over the page takes the keys first — see `ui`.
        if self.dialog.is_none() {
            let _ = self.picker_keys(ui, kind);
        }
        let scale = self.scale;
        let rows = self.picker_len(kind);

        // The page's own controls live in its foot, in the same corner as every other page's — the
        // action beside the way back, labelled with the keys they mirror.
        let (choose, back, new_route) =
            crate::ui::style::foot_panel(ui, FOOT_ID, &mut self.foot_height, |ui| {
                let mut choose = false;
                let mut back = false;
                let mut new_route = false;
                ui.horizontal(|ui| {
                    // The way out at the **left** end of the foot now, and what the page itself does at the
                    // right — the two ends the settings page and the home screen keep them at
                    // ("Choose und Back tauschen"). Read left to right, so nothing here needs a mirrored
                    // layout for the way out any more.
                    back = crate::ui::style::back_button(ui, "esc", scale);
                    // The page's own action, at the right end: in a right-to-left layout the first widget
                    // given to it is the rightmost, so the amber *Choose* goes in first.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        choose = crate::ui::style::shortcut(
                            crate::ui::style::action_button_with_icon(
                                ui,
                                rows > 0,
                                crate::ui::icons::CHOOSE,
                                "Choose",
                                scale,
                            ),
                            "Enter",
                            scale,
                        )
                        .clicked();
                        // A route is designed here, where the routes are listed: the page that would list a new
                        // one is the page that offers to make it — and the page that lists one offers to change
                        // or drop it.
                        if kind == Kind::Virtual {
                            // The same constructor `Choose` uses, and the same label size: a second way to act that
                            // is half the height of the first reads as a second-class one.
                            let label = crate::ui::style::CONTROL_PT * scale;
                            new_route = crate::ui::style::shortcut(
                                crate::ui::style::button_with_icon(
                                    ui,
                                    crate::ui::style::Variant::Secondary,
                                    crate::ui::icons::ADD,
                                    "New route",
                                    label,
                                ),
                                "n",
                                scale,
                            )
                            .clicked();
                        }
                    });
                });
                ui.add_space(4.0);
                let status = self
                    .status
                    .as_deref()
                    .map(|text| (text, self.status_is_error));
                foot_status(ui, status, scale);
                (choose, back, new_route)
            });
        if choose && rows > 0 {
            self.choose(kind);
        }
        if back {
            self.picker = None;
        }
        if new_route {
            self.open_editor(None);
            return StartAction::None;
        }

        // A square pressed in the list, acted on after it is drawn: opening the editor borrows the screen the
        // list is being drawn from.
        let mut square: Option<(usize, usize)> = None;

        // The shape of the route the marker stands on, pinned above the foot: a row carries a thumbnail, the
        // page says what the rider is about to ride. The room is reserved here and not with a nested panel —
        // a panel inside a page sizes itself from its content and draws over the foot when it does not fit.
        let shape = self.selection(kind);
        // What a row of this list carries at its right end — one answer for the table below and for the square
        // the table reports back.
        let controls = kind.controls();
        let full = ui.available_rect_before_wrap();
        let line_h = ROW_PT * scale * 1.8;
        let strip_h = if shape.is_some() {
            crate::ui::profile::STRIP_HEIGHT_PT * scale + line_h + 10.0 * scale
        } else {
            0.0
        };
        let strip =
            egui::Rect::from_min_max(egui::pos2(full.left(), full.bottom() - strip_h), full.max);
        let list = egui::Rect::from_min_max(full.min, egui::pos2(full.right(), strip.top()));

        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
        // The list scrolls, because a library is a list that grows: what does not fit in the window is
        // reachable, instead of running under the corner the lines live in.
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.add_space(16.0 * scale);
                // The heading is the kind of route and nothing else: both sentences are gone. The rider's own
                // files never needed one, and the sessions' ("a built-in session - a generated line with no
                // place behind it") answered a question the ride itself answers when it matters — the map chip
                // says why it cannot be drawn, on the screen where a rider tries it.
                ui.label(RichText::new(kind.title()).size(TITLE_PT * scale).strong());
                ui.add_space(crate::ui::style::TITLE_GAP_PT * scale);
                ui.separator();
                ui.add_space(6.0);

                if kind == Kind::Real && self.library.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "no routes yet - put GPX/TCX files into {}, or import them on the config page",
                            self.library.dir.display()
                        ))
                        .size(BODY_PT * scale)
                        .weak(),
                    );
                } else {
                    // The same table the ride list draws: a picture, the name that gives way, the numbers
                    // right-aligned beside it, a heading row outside the scroll area, and the plate under
                    // the pointer and under the row the cursor is on ("diese [die History] ist die gute
                    // Referenz").
                    let (columns, rows) = self.picker_table(kind);
                    let outcome = crate::ui::table::show(
                        ui,
                        &columns,
                        &rows,
                        Some(self.cursor(kind)),
                        &egui::FontId::proportional(ROW_PT * scale),
                        ui.visuals().text_color(),
                        ui.visuals().weak_text_color(),
                        self.config.profile.steep_max_pct,
                        // The rider's own routes run the whole width, as the ride list's table does — with
                        // six columns and a date in them, they earn it. The sessions and the workouts do
                        // not: three columns stretched across the window would put their numbers a hand's
                        // width away from the names they belong to.
                        f32::INFINITY,
                        &mut self.picker_widths,
                        // What a row of **this** list carries: a session its two squares, a workout the bin,
                        // a GPX file nothing (see [`Kind::controls`]).
                        &controls,
                    );
                    if let Some(row) = outcome.clicked {
                        self.set_cursor(kind, row);
                    }
                    if let Some((row, control)) = outcome.control {
                        // A square is not a row: the row's click would otherwise pick it as well.
                        square = Some((row, control));
                    }
                    if let Some(row) = outcome.double_clicked {
                        // The row that was clicked is the one that is taken, so the click has to land
                        // before the choice is made about it — the same in this list as in the ride list.
                        self.set_cursor(kind, row);
                        self.choose(kind);
                    }
                }
            });
        });

        // The selected route's own shape — or a workout's prescription — in the app's own picture of a
        // gradient (or of a load) on a fixed axis: the same columns, colours and axis as a row's thumbnail and
        // as the ride's own strip, so one thing cannot look like two on two screens. Its name and its numbers
        // stand under it.
        if let Some(shape) = &shape {
            let picture = egui::Rect::from_min_max(
                strip.min,
                egui::pos2(strip.right(), strip.bottom() - line_h - 6.0 * scale),
            );
            let painter = ui.painter_at(picture);
            shape.draw(&painter, picture, self.config.profile.steep_max_pct);
            let units = Units::from_name(&self.config.ui.units);
            ui.put(
                egui::Rect::from_min_max(
                    egui::pos2(strip.left(), picture.bottom() + 6.0 * scale),
                    strip.max,
                ),
                egui::Label::new(
                    RichText::new(shape.line(&units))
                        .size(ROW_PT * scale)
                        .color(crate::ui::style::GREY),
                ),
            );
        }

        if let Some((row, control)) = square {
            self.set_cursor(kind, row);
            if controls.is_edit(control) {
                self.open_editor(Some(row));
            } else {
                self.ask_delete(kind, row);
            }
            return StartAction::None;
        }
        StartAction::None
    }

    /// The rows of a picker, as the shared table draws them: the cells in the order [`Kind::columns`]
    /// declares, the picture of the route, and — for a file that cannot be read — the fault colour and the
    /// reason as the row's tooltip.
    ///
    /// Built per frame and not cached: the strings are a handful of numbers, unlike the ride list's nine
    /// formatted cells per ride. The **picture** is the one thing that costs something — a route's shape is
    /// not in its library row, so the file is parsed again, once per file ever (see
    /// [`StartScreen::route_picture`]).
    fn picker_table(&mut self, kind: Kind) -> (Vec<crate::ui::table::Column>, Vec<PickerRow>) {
        use crate::ui::table::{name, number, text};
        let units = Units::from_name(&self.config.ui.units);
        let columns = match kind {
            Kind::Virtual => VIRTUAL_COLUMNS.to_vec(),
            // The workouts' own list: their length and their load, where a route's row has a distance and a
            // climb. Two columns that belong to one kind of file and would be empty on every route's row.
            Kind::Workout => WORKOUT_COLUMNS.to_vec(),
            Kind::Real => {
                // A column is drawn only where the files fill it: a route drawn but never ridden carries no
                // timestamps, and a column of dashes says less than no column at all. "Und auch ein Datum,
                // wenn es das gibt."
                let dated = self.library.routes.iter().any(|r| r.started_at.is_some());
                let timed = self.library.routes.iter().any(|r| r.duration_s.is_some());
                let mut columns = vec![name("route")];
                if dated {
                    columns.push(text("when"));
                }
                columns.push(number("distance"));
                if timed {
                    columns.push(number("time"));
                }
                columns.push(number("up"));
                columns.push(number("climbs"));
                columns
            }
        };
        let rows = match kind {
            Kind::Virtual | Kind::Workout => self
                .profiles
                .of_kind(kind.file_kind())
                .map(|route| folder_row(&units, route))
                .collect(),
            Kind::Real => {
                // A copy of the rows, so that reading a picture (which parses a file and caches it) can take
                // `&mut self` while the rows are being built. A library row is a path, a name and a handful of
                // numbers — there is no payload to copy.
                let routes = self.library.routes.clone();
                let dated = columns.iter().any(|column| column.heading == "when");
                let timed = columns.iter().any(|column| column.heading == "time");
                let offset = crate::history::local_offset();
                let mut rows = Vec::with_capacity(routes.len());
                for route in &routes {
                    let picture = match route.error {
                        // A file that cannot be read has no shape to draw — and no numbers either.
                        Some(_) => Vec::new(),
                        None => crate::ui::profile::decimate(
                            &self.route_picture(&route.path),
                            crate::ui::profile::PREVIEW_COLUMNS,
                        ),
                    };
                    // The cells are built in the order the columns were: the name, the day it was recorded
                    // (where the files have one), the distance, the time it took, the climb and the ascent.
                    let mut cells = vec![route.name.clone()];
                    if dated {
                        cells.push(
                            route
                                .started_at
                                .map(|started| crate::history::format_started(started, offset))
                                .unwrap_or_default(),
                        );
                    }
                    if route.error.is_some() {
                        // What is said instead of numbers, in the column the numbers would have started in.
                        cells.push("unreadable".to_string());
                    } else {
                        cells.push(
                            route
                                .distance_m
                                .map(|distance| units.format_distance(distance))
                                .unwrap_or_else(|| "no elevation".into()),
                        );
                        if timed {
                            cells.push(
                                route
                                    .duration_s
                                    .map(Units::format_duration)
                                    .unwrap_or_default(),
                            );
                        }
                        cells.push(
                            route
                                .ascent_m
                                .map(|ascent| units.format_elevation(ascent))
                                .unwrap_or_default(),
                        );
                        cells.push(match route.climbs {
                            0 => String::new(),
                            1 => "1 climb".to_string(),
                            climbs => format!("{climbs} climbs"),
                        });
                    }
                    cells.resize(columns.len(), String::new());
                    rows.push(PickerRow {
                        cells,
                        picture,
                        // A file of the rider's own is a route: only the folder's `.erg` files are workouts.
                        workout: None,
                        fault: route.error.clone(),
                        hint: Some(
                            route
                                .error
                                .clone()
                                .unwrap_or_else(|| route.path.display().to_string()),
                        ),
                    });
                }
                rows
            }
        };
        (columns, rows)
    }

    /// The picture of one route file, at the width a page-wide picture is drawn with.
    ///
    /// Read **once per file** and kept: the library row carries the route's distance and its climb but not
    /// the shape of it, so the file is parsed again — the same trade the ride list makes for a ride's own
    /// TCX, and the reason the second opening of a picker is cheaper than the first. The row's thumbnail is
    /// [`crate::ui::profile::decimate`]d out of this, so one read serves both sizes.
    fn route_picture(&mut self, path: &std::path::Path) -> Vec<f64> {
        if let Some(picture) = self.pictures.get(path) {
            return picture.clone();
        }
        let picture = match crate::route::load::load(path) {
            Ok(route) => {
                let profile =
                    crate::route::profile::ElevationProfile::from_route(&route, &self.profile_cfg);
                if profile.is_empty() {
                    Vec::new()
                } else {
                    crate::ui::profile::grades_over(
                        profile.total_distance_m,
                        crate::ui::profile::WIDE_COLUMNS,
                        |distance| {
                            profile
                                .at_distance(distance)
                                .map(|reading| reading.gradient_pct)
                                .unwrap_or(0.0)
                        },
                    )
                }
            }
            Err(_) => Vec::new(),
        };
        self.pictures.insert(path.to_path_buf(), picture.clone());
        picture
    }

    /// What the page draws **above its foot** for the row the marker stands on: a route's shape, or a
    /// workout's prescription.
    ///
    /// One at a time — the marker stands on one row — and the page draws whatever it is handed, which is what
    /// keeps a route and a workout from needing two blocks of drawing code.
    fn selection(&mut self, kind: Kind) -> Option<Selection> {
        if kind == Kind::Workout {
            // The workout itself, cloned out of the folder row: its prescription is the picture, exactly as
            // the ride's own strip draws it.
            let workout = self.folder_route(kind, self.cursor(kind))?.erg()?.clone();
            return Some(Selection::Workout(workout));
        }
        self.selected_shape(kind).map(Selection::Route)
    }

    /// The shape of the route the marker stands on: what the strip above the foot draws.
    ///
    /// `None` where there is nothing to draw — no row, or a file that cannot be read (its row says so, and a
    /// picture of a route that does not parse would be a picture of a guess).
    fn selected_shape(&mut self, kind: Kind) -> Option<RouteShape> {
        // A workout has no shape to draw in a gradient picture — a load over time is not a gradient over a
        // distance — so the strip above the foot is not drawn for its list at all.
        if kind == Kind::Workout {
            return None;
        }
        match kind {
            Kind::Virtual => {
                // The **list's** cursor through the folder: the sessions' list is one of the folder's two
                // windows, so its row 3 is not the folder's row 3.
                let route = self.folder_route(kind, self.cursor(kind))?;
                let session = route.session()?;
                Some(RouteShape {
                    name: route.name.clone(),
                    distance_m: session.distance_m(),
                    gain_m: session.gain_m(),
                    // Cheap: a session is a handful of stretches, so its shape is arithmetic and needs no
                    // cache.
                    grades: crate::ui::profile::grades_over(
                        session.distance_m().max(1.0),
                        crate::ui::profile::WIDE_COLUMNS,
                        |distance| session.grade_at(distance),
                    ),
                })
            }
            Kind::Real => {
                let row = self.cursor(kind);
                // Taken out of the row before the picture is read: reading one parses a file and takes
                // `&mut self`, and the row is borrowed from the library.
                // (A workout never reaches here: its list has no shape to draw.)
                let (name, distance_m, gain_m, path) = {
                    let route = self.library.routes.get(row)?;
                    if route.error.is_some() {
                        return None;
                    }
                    (
                        route.name.clone(),
                        route.distance_m.unwrap_or(0.0),
                        route.ascent_m.unwrap_or(0.0),
                        route.path.clone(),
                    )
                };
                let grades = self.route_picture(&path);
                if grades.is_empty() {
                    return None;
                }
                Some(RouteShape {
                    name,
                    distance_m,
                    gain_m,
                    grades,
                })
            }
            // Never reached (the list has no strip, and that is checked at the top), and written out so that a
            // third list cannot be added without deciding what its strip draws.
            Kind::Workout => None,
        }
    }
}

/// One line of a picker's table: the cells in the order of the kind's columns, the picture of the route, and
/// what is wrong with it (a file that cannot be read: the row in the fault colour, the reason on hover).
struct PickerRow {
    cells: Vec<String>,
    /// The shape a **route** is drawn by: its gradients, one per column of the picture. Empty for a workout
    /// (whose picture is its prescription) and for a file that cannot be read.
    picture: Vec<f64>,
    /// The **workout** this row is, when it is one: what its picture is drawn from — the load it prescribes,
    /// read straight from the file, exactly as the strip under the ride draws it.
    workout: Option<crate::erg::ErgWorkout>,
    fault: Option<String>,
    /// The sentence the table has no column for — a session's own note.
    hint: Option<String>,
}

impl crate::ui::table::Rows for Vec<PickerRow> {
    fn len(&self) -> usize {
        self.as_slice().len()
    }

    fn cells(&self, row: usize) -> &[String] {
        &self[row].cells
    }

    fn thumb(&self, row: usize) -> crate::ui::table::Thumb<'_> {
        // One answer from the row's own data: a workout is pictured by its prescription, a route by its
        // gradients. Two rows of two different lists never share a picture shape, and neither does one list's
        // row.
        match &self[row].workout {
            Some(workout) => crate::ui::table::Thumb::Workout(workout),
            None => crate::ui::table::Thumb::Grades(&self[row].picture),
        }
    }

    fn row_colour(&self, row: usize) -> Option<Color32> {
        self[row]
            .fault
            .as_ref()
            .map(|_| Color32::from_rgb(235, 110, 110))
    }

    fn hint(&self, row: usize) -> Option<&str> {
        self[row].hint.as_deref()
    }
}

/// The route the marker stands on, as the strip above the foot draws it: its name, its two numbers and its
/// gradient picture at the width a page-wide picture has.
struct RouteShape {
    name: String,
    distance_m: f64,
    gain_m: f64,
    grades: Vec<f64>,
}

/// What a picker page draws above its foot: the thing the marker is standing on.
///
/// A route is a shape over a distance, a workout is a load over time — the same two things a row's own
/// picture can be ([`crate::ui::table::Thumb`]), and the same two drawings: the picture above the foot is the
/// row's thumbnail at page width, so what a rider selects is what he saw in the list.
enum Selection {
    Route(RouteShape),
    Workout(crate::erg::ErgWorkout),
}

impl Selection {
    /// The picture itself, at page width.
    fn draw(&self, painter: &egui::Painter, rect: egui::Rect, steep_max_pct: f64) {
        match self {
            Selection::Route(shape) => {
                crate::ui::profile::preview(painter, rect, &shape.grades, steep_max_pct);
                // The same kilometre marks the editor draws: a shape without a scale is a shape you cannot
                // measure a stretch on.
                crate::ui::profile::kilometre_lines(painter, rect, shape.distance_m);
            }
            Selection::Workout(workout) => crate::ui::workout::thumb(painter, rect, workout),
        }
    }

    /// What the thing *is*, in the one line under the picture — read off the same values the row shows, so
    /// the page and the list cannot name the same thing with two different sentences.
    fn line(&self, units: &Units) -> String {
        match self {
            Selection::Route(shape) => format!(
                "{}  -  {}  -  {} up",
                shape.name,
                units.format_distance(shape.distance_m),
                units.format_elevation(shape.gain_m),
            ),
            // The workout's own sentence, the one its row carries as a tip.
            Selection::Workout(workout) => workout_line(workout),
        }
    }
}

/// Which digit each surface answers to, in the order of [`SurfaceKind::ALL`] — one list for both, so the key
/// that is *pressed* and the key a chip's tooltip *shows* cannot drift apart.
const SURFACE_KEYS: [(egui::Key, &str); 3] = [
    (egui::Key::Num1, "1"),
    (egui::Key::Num2, "2"),
    (egui::Key::Num3, "3"),
];

/// The hardware's column on the right, and how wide it is before the rider's scaling.
///
/// **350, not 300** (his finding on a Mac with a small monitor): the rows of a connection carry a name, a
/// state and an address, and in 300 points one of them wrapped — a wrapped row is a taller column, and a
/// taller column is what pushes the page's own controls out of sight on a screen that has no room to spare.
const CONNECT_W: f32 = 350.0;
const CONNECT_PANEL_ID: &str = "connection-panel";
/// The air between the column's device rows and the line under them ("nothing connected yet - press
/// Connect"), before the rider's scaling — on top of the page's own padding, which [`crate::ui::style::padded`]
/// puts around that line like everything else this screen lays out.
const CONNECT_NOTE_GAP: f32 = 8.0;
/// The air under the app's mark, so the connection column does not read as the picture's caption.
const LOGO_GAP_PT: f32 = 20.0;

/// The one small line in the bottom-left corner of a page: what it last answered, or the fault it hit.
///
/// **And nothing else.** The keys line and the paths line are gone from these pages („kann Raus - ist nicht
/// immer wahr und jetzt unnötig"): a keys line stops being true the moment a button appears or disappears, and
/// where the library and the import directory live is the Config page's business — the rider asked for a list
/// of routes, not for the app's paths. Both are one line at the one small size ([`crate::ui::style::FOOTNOTE_PT`])
/// because a page that prints its state at a size of its own is a page that disagrees with the next one.
fn foot_status(ui: &mut Ui, status: Option<(&str, bool)>, scale: f32) {
    if let Some((text, is_error)) = status {
        if is_error {
            crate::ui::style::status_error(ui, text, scale);
        } else {
            crate::ui::style::status_line(ui, text, scale);
        }
    }
}

/// The id of this screen's bottom strip, for the shared [`crate::ui::style::foot_panel`] — the home
/// screen and a picker share it, because only one of them is up at a time.
const FOOT_ID: &str = "start-foot";

/// The air between the way out of the app and the settings page beside it, in points before the rider's
/// own *Text size* (the call site scales it, like the buttons beside it).
///
/// More than the `item_spacing` egui gives two controls of one row, because the two are not one act:
/// *Quit* ends the app, *Config* edits it, and two buttons that touch are read as one control ("mehr
/// Abstand zwischen Quit und Config").
const FOOT_GAP_PT: f32 = 18.0;

/// The mark in front of the route the rider has picked: a small filled triangle pointing right.
///
/// **Painted**, like every other marker in this app: egui's default font set has no arrow — a typed `→`
/// arrives as an empty box — and a shape takes its size and colour from the line it stands in front of.
/// It is deliberately **smaller than the line** it points at ("das Dreieck etwas kleiner"): it marks the
/// line, it is not a second thing to read. `line_height` is the height of the text it stands beside.
fn route_marker(ui: &mut Ui, line_height: f32, colour: Color32) {
    let height = line_height * MARKER_OF_LINE;
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(height * MARKER_ASPECT, height),
        egui::Sense::hover(),
    );
    // A shade below the row's centre ("bitte das Dreieck etwas weiter runter"): a line of text sits on its
    // baseline, so its visual middle is below the middle of its box, and a marker centred on the box floats
    // above the words it belongs to.
    let rect = rect.translate(egui::vec2(0.0, line_height * MARKER_DROP));
    if ui.is_rect_visible(rect) {
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                egui::pos2(rect.left(), rect.top()),
                egui::pos2(rect.left(), rect.bottom()),
                egui::pos2(rect.right(), rect.center().y),
            ],
            colour,
            egui::Stroke::NONE,
        ));
    }
}

/// How tall the route marker stands next to a line of text, as a fraction of that line's height — and how
/// wide the triangle is against its own height. Kept here so a test can say "smaller than the line"
/// against the same number the drawing uses.
const MARKER_OF_LINE: f32 = 0.62;
const MARKER_ASPECT: f32 = 0.68;
/// How far below the row's centre the marker sits, as a fraction of the line's height.
const MARKER_DROP: f32 = 0.14;

/// What a row of the **archive** is taken over as when the rider picks it.
///
/// A ride that was a **workout** is that workout again — the prescription is in the ride's own files, and the
/// recorded track of a workout is not a road, so riding the track would be riding something nobody asked for.
/// Everything else is the ride's own track: the file is the route.
///
/// The second half of the answer is what to say in the foot, and there is only one thing to say: a ride that
/// *was* a workout whose files do not hold the prescription (recorded before the app kept one) falls back to
/// its track, and a rider is owed the reason rather than a silent flat road.
fn taken_over(
    path: PathBuf,
    name: String,
    workout: bool,
    prescription: Option<crate::erg::ErgWorkout>,
) -> (Choice, Option<String>) {
    if let Some(workout) = prescription {
        return (Choice::Workout(workout), None);
    }
    let note = workout.then(|| {
        format!(
            "{name} was a workout, and its own files do not hold the prescription it was ridden to - riding \
             the recorded track instead"
        )
    });
    (Choice::RideFile { path, name }, note)
}

/// One row of a folder list: a session's numbers and its shape, a workout's length and its load, or the reason
/// a file of either kind could not be read.
///
/// One function for both lists, because the *row* is the same object in both — a file of the folder — and the
/// only thing that differs is what its columns are called. A file that cannot be read says so in the column the
/// numbers would have started in, and carries its reason as the fault: the same rule the library follows.
fn folder_row(units: &Units, route: &crate::profiles::VirtualRoute) -> PickerRow {
    let session = route.session();
    let workout = route.erg();
    let cells = match (session, workout) {
        (Some(session), _) => vec![
            route.name.clone(),
            units.format_distance(session.distance_m()),
            units.format_elevation(session.gain_m()),
        ],
        // A workout's own two numbers, where a route's row has a distance and a climb.
        (None, Some(workout)) => vec![
            route.name.clone(),
            Units::format_duration(workout.duration_s()),
            format!("{:.0} W", workout.average_w()),
        ],
        (None, None) => vec![route.name.clone(), "unreadable".to_string(), String::new()],
    };
    PickerRow {
        cells,
        // A route is pictured by its gradients; a workout keeps its own prescription for its picture, and
        // its `picture` stays empty — the two are drawn by two different jobs (see `table::Thumb`).
        picture: session.map_or_else(Vec::new, |session| {
            crate::ui::profile::decimate(
                &crate::ui::profile::grades_over(
                    session.distance_m().max(1.0),
                    crate::ui::profile::WIDE_COLUMNS,
                    |distance| session.grade_at(distance),
                ),
                crate::ui::profile::PREVIEW_COLUMNS,
            )
        }),
        workout: workout.cloned(),
        fault: route.error.clone(),
        hint: match (&route.error, session, workout) {
            (Some(reason), _, _) => Some(reason.clone()),
            (None, Some(session), _) if !session.note.is_empty() => Some(session.note.clone()),
            // The workout's own sentence: what a rider wants to know before he starts it is how long it is and
            // how hard, which is what its line says.
            (None, None, Some(workout)) => Some(workout_line(workout)),
            // A file with nothing to say about itself says where it is instead: the one thing a rider who wants
            // to change it needs.
            _ => Some(route.path.display().to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, Paths, SurfaceMode};
    use crate::ui::profile::PREVIEW;

    /// The square plates a row's own buttons are drawn as — the only squares the ride list draws, and the
    /// same rule the list's own tests use: a test presses what the app drew.
    fn row_buttons(output: &egui::FullOutput) -> Vec<egui::Rect> {
        let mut found: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.corner_radius == egui::CornerRadius::same(6)
                        && (rect.rect.width() - rect.rect.height()).abs() < 1.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| {
            a.center()
                .y
                .total_cmp(&b.center().y)
                .then(a.center().x.total_cmp(&b.center().x))
        });
        found
    }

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

    /// A config whose library lives in the scratch area, so the test never touches the rider's own
    /// routes. The shelf it hands back is a directory to import **from**, which the tests drive by hand:
    /// the real path goes through the desktop's file dialog, and no test can press that.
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
                ..Paths::default()
            },
            ..Config::default()
        };
        (config, root.join("config.toml"), library, shelf)
    }

    /// The difficulty slider is **the settings page's slider**, one control tall with the value in a padded
    /// field beside the rail — only the rail is wider here, because the row has nothing else in it.
    ///
    /// His finding: it had been shrunk to the height of its own writing ("no padding around the value"), and
    /// the config's row is the one that fits ("siehe config ... dort passt es").
    #[test]
    fn the_difficulty_slider_is_a_control_tall() {
        let (config, path, _library, _shelf) = scratch("slider-size");
        let mut screen = StartScreen::new(&config, &path, None, None);
        screen.with_ble(None, None);
        let ctx = crate::ui::style::headless_context();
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

        // The value the slider writes: "1.00" is what a fresh screen shows.
        let value = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text == "1.00" => Some(text.pos),
                _ => None,
            })
            .expect("the slider's value is written beside it");
        let plates: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == crate::ui::style::INK => Some(rect.rect),
                _ => None,
            })
            .collect();
        let field = plates
            .iter()
            .find(|plate| plate.contains(value))
            .expect("the value stands in a field");

        // A control's height, as the settings page's slider has it — not the height of the writing.
        let control = crate::ui::style::CONTROL_HEIGHT_EM * crate::ui::style::ROOT_PT;
        assert!(
            (field.height() - control).abs() < 1.0,
            "the value's field is a control tall: {} against {control}",
            field.height()
        );
        // And the rail is this page's own: 220 px, so 58 steps are steps.
        let rail = plates
            .iter()
            .find(|plate| plate.height() < 12.0 && plate.width() > 150.0)
            .expect("the rail");
        assert!(
            (rail.width() - 220.0).abs() < 1.0,
            "the rail keeps the page's own width: {}",
            rail.width()
        );
    }

    /// The foot's controls stay **inside** the window, even when it is smaller than the app asks for.
    ///
    /// His finding on a Mac with a small monitor: the buttons in the foot were not visible any more. The
    /// layout is the one thing this test can hold on to — the foot is a bottom panel and is reserved before
    /// the content, so what it draws must stand inside the frame it was drawn into, at the app's own minimum
    /// size and below it.
    #[test]
    fn the_foot_stays_inside_a_small_window() {
        for (w, h) in [(1280.0, 720.0), (1024.0, 640.0)] {
            let (config, path, _library, _shelf) = scratch(&format!("foot-{w}"));
            let mut screen = StartScreen::new(&config, &path, None, None);
            screen.with_ble(None, None);
            let ctx = crate::ui::style::headless_context();
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(w, h),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );

            let frame = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(w, h));
            let mut seen = Vec::new();
            for clipped in &output.shapes {
                if let egui::Shape::Text(text) = &clipped.shape {
                    let label = text.galley.text();
                    if ["Quit", "Config", "CONNECTION"].contains(&label) {
                        seen.push((label.to_string(), text.pos));
                    }
                }
            }
            for (label, pos) in &seen {
                assert!(
                    frame.contains(*pos),
                    "{label} stands outside a {w}x{h} window, at {pos:?}"
                );
            }
            assert_eq!(
                seen.len(),
                3,
                "the foot's two buttons and the column are all drawn at {w}x{h}: {seen:?}"
            );
            output.textures_delta.clear();
        }
    }

    /// The mark of the app heads the **connection column**, and it is *this* artwork.
    ///
    /// A picture cannot be read out of a synthetic frame the way a label can, so the assertion is the shape it
    /// is drawn as: in egui 0.36 an unrotated image is a filled **rectangle carrying a texture** (the mesh path
    /// is only taken for a rotated one), and that texture has to be the one the screen uploaded.
    ///
    /// The placement is the point of the test now: the mark stood over the form until a Mac with a small
    /// monitor showed that the form needs that height more than the picture does — so it heads the column on
    /// the right, above the connection and a little apart from it, and the form's first section stands to its
    /// left. The one rule that is easy to get wrong stays: nothing typed is printed on the head. The printed
    /// name survives as the fallback for a picture that will not decode, because a home screen that prints
    /// "rustbike" under a wordmark that already says it would say it twice.
    #[test]
    fn the_mark_heads_the_connection_column_in_place_of_its_printed_name() {
        let (config, path, _library, _shelf) = scratch("logo");
        let mut screen = StartScreen::new(&config, &path, None, None);
        // The column the mark lives in: the app gives every home screen one (`with_ble`), because it is the
        // panel that says there is nothing connected yet.
        screen.with_ble(None, None);
        let ctx = crate::ui::style::headless_context();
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

        let handle = screen
            .logo
            .as_ref()
            .and_then(|art| art.as_ref().ok())
            .cloned()
            .expect("the home screen uploads its mark");

        let textured: Vec<egui::epaint::RectShape> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill_texture_id() != egui::TextureId::default() => {
                    Some(rect.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            textured.len(),
            1,
            "exactly one picture stands on the home screen, and it is the mark"
        );
        let mark = &textured[0];
        assert_eq!(mark.fill_texture_id(), handle.id(), "and it is the mark");

        let expected = crate::ui::logo::LOGO_PT * screen.scale;
        assert!(
            (mark.rect.height() - expected).abs() < 1.0,
            "drawn at the head's height: {} instead of {expected}",
            mark.rect.height()
        );
        let aspect = mark.rect.width() / mark.rect.height();
        assert!(
            (aspect - 227.127 / 185.703).abs() < 0.01,
            "in the picture's own proportions: {aspect}"
        );

        // Centred in the **column**, not in the window: the column is CONNECT_W points of the frame, inside
        // the page's own right padding, and the mark sits on the middle of that.
        let column_middle = 1440.0 - crate::ui::style::PAGE_PAD - CONNECT_W * screen.scale / 2.0;
        assert!(
            (mark.rect.center().x - column_middle).abs() < 2.0,
            "centred in the connection column: {} vs {column_middle}",
            mark.rect.center().x
        );

        // It heads the connection: the column's own label stands **below** the picture, with the air of
        // LOGO_GAP_PT between them, and the form's first section stands to the left of it.
        let connection = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "CONNECTION" => Some(text.pos.y),
                _ => None,
            })
            .expect("the column still names itself");
        assert!(
            mark.rect.bottom() + LOGO_GAP_PT * screen.scale <= connection,
            "the connection stands under the mark, a gap apart: {} + {} vs {connection}",
            mark.rect.bottom(),
            LOGO_GAP_PT * screen.scale
        );
        let first_section = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "ROUTE" => Some(text.pos.x),
                _ => None,
            })
            .expect("the first section label is still there");
        assert!(
            first_section < mark.rect.left(),
            "the form stands beside the mark, not under it: {first_section} vs {}",
            mark.rect.left()
        );

        let gone = [
            "rustbike",
            "pick a route, the surface and the view, start the ride",
        ];
        let printed: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .filter(|text| gone.contains(&text.as_str()))
            .collect();
        assert!(
            printed.is_empty(),
            "neither the name nor the tagline is printed under the picture: {printed:?}"
        );

        // A frame's texture deltas belong to a backend that does not exist here.
        output.textures_delta.clear();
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
        let ctx = crate::ui::style::headless_context();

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

    /// The home screen's buttons are Bootstrap buttons too ("jetzt gerne die buttons in der restlichen App
    /// anpassen"): the amber plate for the one that acts (and only once a route is picked — an amber
    /// button that is not allowed to be pressed is the disabled look on purpose), the filled navy trio for
    /// the three ways to a route, the outlined pair for the settings page and the way out. Read off the
    /// shapes the screen draws, not off the call.
    #[test]
    fn the_lists_buttons_carry_the_bootstrap_shape() {
        use crate::ui::style::AMBER;

        let (config, config_path, _library, _shelf) = scratch("buttons");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // A screen that can begin a ride: the button only exists when the hardware is in.
        screen.with_ble(Some(25.0), None);
        // A picked route: the one amber button of the screen is the ride this is all about, and it is only
        // enabled once there is something to ride.
        screen.choice = Some(Choice::Profile(crate::profiles::shipped()[0].clone()));
        let ctx = crate::ui::style::headless_context();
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
            "the Start ride button is the amber plate: {plates:?}"
        );
        assert!(
            plates
                .iter()
                .filter(|plate| plate.fill == crate::ui::style::INK)
                .count()
                >= 3,
            "the three ways to a route are the filled neutral ones: {plates:?}"
        );
        assert!(
            plates
                .iter()
                .filter(
                    |plate| plate.fill == egui::Color32::TRANSPARENT && plate.stroke.width >= 1.0
                )
                .count()
                >= 2,
            "Config and Quit are outlined ones: {plates:?}"
        );
        assert!(plates.len() >= 6, "all six are shaped: {plates:?}");

        // And the three ways to a route sit **together in the content**, while the foot carries the ride
        // and the way out of the app — his words: "der config button auf der startseite muss auch in den
        // footer" / "history muss nach oben zu den beiden anderen strecken-buttons".
        let at = |needle: &str| -> f32 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == needle => Some(text.pos.y),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{needle} was not drawn"))
        };
        assert!(
            (at("Real route") - at("History")).abs() < 2.0,
            "the ride list is one of the three ways to a route, in the same row"
        );
        assert!(
            (at("Virtual route") - at("History")).abs() < 2.0,
            "and so is the second picker"
        );
        assert!(
            at("Config") > at("History") && at("Start ride") > at("History"),
            "Config and the ride itself are in the foot, below the content"
        );

        // Within the strip: what is about the *app* rather than about this ride at the **left** end —
        // the way out and the settings page, a step apart — and the ride itself at the right, where the
        // eye arrives after the form ("Quit | Config ..... Start ride").
        let at_x = |needle: &str| -> f32 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == needle => Some(text.pos.x),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{needle} was not drawn"))
        };
        let width = 1440.0;
        assert!(
            at_x("Quit") < width * 0.3,
            "Quit sits at the left end of the strip, not at {}",
            at_x("Quit")
        );
        assert!(
            at_x("Config") > at_x("Quit"),
            "with Config to its right: Quit at {}, Config at {}",
            at_x("Quit"),
            at_x("Config")
        );
        // The two of the app are a step further apart than two controls of one row: their own air
        // (`FOOT_GAP_PT`) on top of what egui gives them. Measured, so an edit that drops the space
        // between them fails here — without it the two labels stand 135 px apart at this window size,
        // and with it 164.
        assert!(
            at_x("Config") - at_x("Quit") > 150.0,
            "and more air between the two than two controls of one row get: {}",
            at_x("Config") - at_x("Quit")
        );
        assert!(
            at_x("Start ride") > width * 0.6,
            "and the ride itself at the right end, not at {}",
            at_x("Start ride")
        );
    }

    /// What is about to be ridden is the one line in **white**, with the app's route marker in front of it
    /// — "die gewählte Strecke muss deutlicher (weiss) angezeigt werden (vielleicht noch ein arrow-right?
    /// voranstellen)", and then "das Dreieck etwas kleiner und unser blau als Farbe verwenden". Until
    /// something is picked the line stays the weak grey of a field label, and no marker is drawn. The
    /// marker is **painted** (egui's default font set has no arrow), wears [`crate::ui::style::BLUE`] —
    /// the map's position-marker tone — and is smaller than the line it points at.
    #[test]
    fn the_picked_route_is_white_with_a_marker_in_front() {
        let (config, config_path, _library, _shelf) = scratch("picked-route");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        // A frame of the screen, and with it the tone its own style calls "selected" — the fill of the
        // chosen surface chip. Both are handed back together: the marker filter below needs a tone, and the
        // tone belongs to the frame that drew it.
        let frame = |screen: &mut StartScreen| {
            let mut selection = egui::Color32::TRANSPARENT;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    selection = crate::ui::style::AMBER;
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            (output, selection)
        };
        // The summary line as it is drawn: where it starts, and in which colour.
        let summary = |output: &egui::FullOutput, needle: &str| -> (f32, egui::Color32) {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text().contains(needle) => {
                        Some((text.pos.x, text.galley.job.sections[0].format.color))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no line containing {needle}"))
        };
        // The marker as it was drawn: where its tip is, how tall it is, and in which colour. Only the paths
        // wearing the route row's own tone count: the chips of the surface and view rows are drawn with
        // filled shapes too (the glider's triangle, the flag of the distance bar), and they are not markers.
        let markers = |output: &egui::FullOutput,
                       tone: egui::Color32|
         -> Vec<(egui::Pos2, f32, egui::Color32)> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Path(path) if path.fill == tone => {
                        let top = path.points.iter().map(|p| p.y).fold(f32::MAX, f32::min);
                        let bottom = path.points.iter().map(|p| p.y).fold(f32::MIN, f32::max);
                        Some((path.points[0], bottom - top, path.fill))
                    }
                    _ => None,
                })
                .collect()
        };

        // The pictures drawn on this page: the app's plate, and only where a route is picked.
        let pictures = |output: &egui::FullOutput| -> Vec<egui::Rect> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(plate) if plate.fill == crate::ui::profile::PREVIEW_BG => {
                        Some(plate.rect)
                    }
                    _ => None,
                })
                .collect()
        };

        // Nothing picked: the line says so, in the weak colour, and there is no picture.
        let _ = frame(&mut screen);
        let (output, _) = frame(&mut screen);
        let (_, colour) = summary(&output, "no route picked yet");
        assert_ne!(
            colour,
            egui::Color32::WHITE,
            "nothing picked is not the ride"
        );
        assert!(
            pictures(&output).is_empty(),
            "and no picture is drawn in front of it"
        );

        // Picked: white, and **its own shape** sits to the left of the text where the triangle used to stand.
        screen.choice = Some(Choice::Profile(crate::profiles::shipped()[2].clone()));
        let _ = frame(&mut screen);
        let (output, tone) = frame(&mut screen);
        let (x, colour) = summary(&output, &crate::profiles::shipped()[2].name);
        assert_eq!(colour, egui::Color32::WHITE, "the picked route is white");
        let pictures = pictures(&output);
        assert_eq!(pictures.len(), 1, "one picture: {pictures:?}");
        let picture = pictures[0];
        assert!(
            picture.right() < x,
            "the picture stands in front of the line: {} against {x}",
            picture.right()
        );
        assert!(
            picture.height() < 40.0,
            "a mini picture, not a control: {} px tall",
            picture.height()
        );
        // The triangle is not drawn any more: a route's shape says more than an arrow in the selection tone.
        assert!(
            markers(&output, tone).is_empty(),
            "no marker in front of the picked route"
        );
    }

    /// Every built-in session carries a small picture of itself, in front of its name — "zeichne für
    /// alle virtuellen Routen eine kleine grafische Profilvorschau und zeige es so an
    /// [graph | Streckenname]". Read off the shapes: one preview plate per session, the name's text to
    /// the right of it, and the row's text smaller than the app's buttons.
    /// The pickers are tables in the same sense the ride list is one — not lists of sentences: a heading row
    /// above the rows, one column per number, the numbers right-aligned so a column can be read down its
    /// length, and the shape of each route in front of its name. Read off the shapes: the headings are drawn
    /// in the weak colour, every distance ends on the same right edge, and the pictures stand in the first
    /// column, at the page's own margin.
    #[test]
    fn the_pickers_are_tables_like_the_ride_list() {
        let (config, config_path, _library, _shelf) = scratch("picker-table");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |key: egui::Key| {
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
        let _ = frame(&mut screen, key(egui::Key::V));
        let output = frame(&mut screen, vec![]);

        // text, left edge, top, colour and the width it was drawn at — the last is what "right-aligned in
        // one column" is measured from.
        type DrawnText = (String, f32, f32, egui::Color32, f32);
        let texts = |output: &egui::FullOutput| -> Vec<DrawnText> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text().to_string(),
                        text.pos.x,
                        text.pos.y,
                        text.galley.job.sections[0].format.color,
                        text.galley.size().x,
                    )),
                    _ => None,
                })
                .collect()
        };
        let all = texts(&output);
        let weak = egui::Visuals::dark().weak_text_color();
        for heading in ["session", "distance", "up"] {
            let found = all
                .iter()
                .find(|(text, ..)| text == heading)
                .unwrap_or_else(|| {
                    panic!("no \"{heading}\" heading in the picker: {all:?}");
                });
            assert_eq!(found.3, weak, "\"{heading}\" is a heading, not a value");
        }
        // Every heading sits on one line, above the first row.
        let heads: Vec<f32> = ["session", "distance", "up"]
            .iter()
            .map(|heading| all.iter().find(|(text, ..)| text == heading).unwrap().2)
            .collect();
        assert!(
            heads.iter().all(|y| (*y - heads[0]).abs() < 0.5),
            "the headings stand on one line: {heads:?}"
        );

        // The numbers are one column each: every distance ends on the same right edge.
        let mut edges: Vec<f32> = Vec::new();
        for profile in crate::profiles::shipped() {
            let units = crate::units::Units::from_name(&config.ui.units);
            let distance = units.format_distance(profile.distance_m());
            let (_, x, _, colour, width) = *all
                .iter()
                .find(|(text, ..)| *text == distance)
                .unwrap_or_else(|| panic!("no distance \"{distance}\" in the picker"));
            assert_ne!(colour, weak, "a value is not a heading");
            edges.push(x + width);
        }
        let first = edges[0];
        assert!(
            edges.iter().all(|edge| (edge - first).abs() < 0.5),
            "the distances are right-aligned in one column: {edges:?}"
        );

        // The pictures stand in the first column, each row's name to the right of it.
        let margin = crate::ui::style::PAGE_PAD;
        let mut plates: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                // The rows' own thumbnails: the page also draws one big picture of the selected route,
                // and that one is not a row.
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::profile::PREVIEW_BG
                        && rect.rect.height() < crate::ui::profile::PREVIEW.y * 4.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        plates.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
        assert_eq!(plates.len(), crate::profiles::shipped().len());
        assert!(
            (plates[0].left() - margin - crate::ui::table::ROW_PAD_X).abs() < 1.0,
            "the picture column starts at the page margin {margin} plus the row's own inset, not at {:.1}",
            plates[0].left()
        );
        let first_name = all
            .iter()
            .find(|(text, ..)| text.starts_with(crate::profiles::shipped()[0].name.as_str()))
            .expect("the first session's name");
        assert!(
            first_name.1 >= plates[0].right(),
            "the name starts at {:.1}, its picture ends at {:.1}",
            first_name.1,
            plates[0].right()
        );
    }

    /// A picker says only what the list cannot: the heading, the rows, and the page's status.
    ///
    /// Both sentences are gone — the rider's own files never needed one (*a GPX or TCX file of your own - a
    /// place that exists* told him what the list already shows), and the sessions' (*a built-in session - a
    /// generated line with no place behind it*) answered a question the **ride** answers where it matters: the
    /// map chip says why it cannot be drawn, on the screen where a rider tries it. So are the foot's hint lines:
    /// the keys are the table above and the buttons beside them, and where the files live is the settings page's
    /// business („kann Raus - ist nicht immer wahr und jetzt unnötig").
    #[test]
    fn the_pickers_carry_no_sentence_and_no_keys() {
        let (config, config_path, _library, _shelf) = scratch("picker-notes");
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |key: egui::Key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let drawn = |screen: &mut StartScreen, events: Vec<egui::Event>| -> Vec<String> {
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
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect()
        };

        for (keycode, heading) in [
            (egui::Key::R, "Real route"),
            (egui::Key::V, "Virtual route"),
        ] {
            let mut screen = StartScreen::new(&config, &config_path, None, None);
            let _ = drawn(&mut screen, key(keycode));
            let texts = drawn(&mut screen, vec![]);
            for gone in [
                "a GPX or TCX file of your own - a place that exists",
                "a built-in session - a generated line with no place behind it",
                "up/down choose   enter take it   esc back",
            ] {
                assert!(
                    !texts.iter().any(|text| text == gone),
                    "{gone:?} is gone from {heading}: {texts:?}"
                );
            }
            assert!(
                !texts.iter().any(|text| text.starts_with("library:")),
                "and the paths with it ({heading}): {texts:?}"
            );
            assert!(
                texts.iter().any(|text| text == heading),
                "the heading is still there ({heading}): {texts:?}"
            );
        }
    }

    /// The way out of a page sits at the **left** end of its foot, on every page: what the page itself does
    /// stays where the hand lands after reading it, everything about leaving is over there. Read off the
    /// drawn plates — the button under the "Back (…)" label against the strip the foot is drawn in — and the
    /// page's own action has to stand to its right.
    #[test]
    fn the_back_button_stands_at_the_left_end_of_the_foot() {
        let (config, config_path, _library, _shelf) = scratch("back-left");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
        let key = |key: egui::Key| {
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
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1440.0, 900.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        let _ = frame(&mut screen, key(egui::Key::R));
        let shapes = frame(&mut screen, vec![]);

        // The strip the foot is drawn in: nothing else on this page has a clip that starts that low.
        let strip = shapes
            .iter()
            .map(|clipped| clipped.clip_rect)
            .filter(|rect| rect.top() > 700.0)
            .fold(egui::Rect::NOTHING, |all, rect| all.union(rect));
        assert!(
            strip.width() > 100.0,
            "the foot's strip is drawn: {strip:?}"
        );

        let plates: Vec<egui::Rect> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.corner_radius == egui::CornerRadius::same(6)
                        && rect.rect.min.y >= strip.min.y =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert!(
            plates.len() >= 2,
            "the foot's buttons are drawn: {plates:?}"
        );

        let back = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Back" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("a Back button is drawn in the foot");
        let back_plate = plates
            .iter()
            .find(|plate| plate.contains(back))
            .unwrap_or_else(|| {
                panic!("the Back label is not inside any plate: {back:?} / {plates:?}")
            });

        assert!(
            (back_plate.min.x - strip.min.x).abs() < 1.0,
            "Back starts at the strip's left edge: {back_plate:?} vs {strip:?}"
        );
        assert!(
            plates.iter().any(|plate| plate.min.x > back_plate.max.x),
            "and the page's own action stands to its right: {plates:?}"
        );
    }

    #[test]
    fn every_profile_row_carries_a_preview_in_front_of_its_name() {
        let (config, config_path, _library, _shelf) = scratch("preview");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |key: egui::Key| {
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
        // The sessions have their own picker now: the home screen's "Virtual route" button (or `v`)
        // opens it, and the frame after that draws it.
        let _ = frame(&mut screen, key(egui::Key::V));
        assert_eq!(
            screen.picker,
            Some(Kind::Virtual),
            "v opens the picker for the built-in sessions"
        );
        let output = frame(&mut screen, vec![]);

        let mut plates: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                // A row's thumbnail, not the big picture of the selected route below the list.
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::profile::PREVIEW_BG
                        && rect.rect.height() < crate::ui::profile::PREVIEW.y * 4.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        plates.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
        assert_eq!(
            plates.len(),
            crate::profiles::shipped().len(),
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
        let (flat_x, row_pt) = row_of(&crate::profiles::shipped()[0].name);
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

        let ramp = crate::profiles::shipped()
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

        let flat = crate::profiles::shipped()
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

        // And a row is smaller than a button of the app, so the list reads as a list and not as a row
        // of controls.
        assert!(
            row_pt < CONTROL_PT * 1.6,
            "a route row is {row_pt} px, a control is {} px",
            CONTROL_PT * 1.6
        );
        assert!(
            (row_pt - ROW_PT * 1.6).abs() < 0.01,
            "the row text is {row_pt} px, ROW_PT * text_scale says {}",
            ROW_PT * 1.6
        );
    }

    /// The foot reads left to right in the order a rider acts: **Connect**, what came of it, and — only
    /// then — the ride. A Start button that stands there while the trainer is missing invites a ride that
    /// cannot happen ("trotzdem gestartet ... keine Fahrt möglich").
    #[test]
    fn the_start_button_only_appears_when_the_hardware_is_in() {
        let (config, config_path, _library, _shelf) = scratch("foot-order");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // Real hardware, nothing in yet.
        screen.with_ble(None, None);
        screen.take_route(Choice::Profile(crate::profiles::shipped()[0].clone()));

        let ctx = crate::ui::style::headless_context();
        let frame = |screen: &mut StartScreen| {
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
            output
        };
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        let output = frame(&mut screen);
        assert!(says(&output, "Connect"), "the way in is there");
        assert!(
            says(&output, "nothing connected yet"),
            "and it says what it is waiting for — in the column the button moved into"
        );
        assert!(
            !says(&output, "Start ride"),
            "no ride is offered while its trainer is missing"
        );

        // A synthetic ride needs no hardware at all, and then the button appears.
        screen.with_ble(Some(25.0), None);
        let output = frame(&mut screen);
        assert!(
            says(&output, "ready"),
            "a synthetic ride is ready by definition"
        );
        assert!(says(&output, "Start ride"), "and can be started");
    }

    /// The Connect button stands in the connection column now — on the right, under the rows it opens —
    /// and no longer in the foot ("verschiebe den Connect Button … in die rechte Spalte unter die
    /// Geräte-Infos"). A claim about a place is a claim about a rect, so it is measured: the label's x is
    /// past the middle of the window (the foot's controls start at the page's own padding) and it stands
    /// below the column's heading, i.e. under the rows.
    #[test]
    fn the_connect_button_stands_in_the_column_and_not_in_the_foot() {
        let (config, config_path, _library, _shelf) = scratch("connect-in-column");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.with_ble(None, None);

        let width = 1440.0;
        let ctx = crate::ui::style::headless_context();
        let frame = |screen: &mut StartScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(width, 900.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut screen);
        let output = frame(&mut screen);
        let at = |needle: &str| -> egui::Pos2 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == needle => Some(text.pos),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{needle} was not drawn"))
        };

        let button = at("Connect");
        assert!(
            button.x > width * 0.6,
            "the button belongs to the column on the right, not to the foot: {button:?} of {width}"
        );
        let heading = at("CONNECTION");
        assert!(
            button.y > heading.y,
            "and under the rows it reports: button {button:?}, heading {heading:?}"
        );
    }

    /// A ride hands its hardware back when it ends, and the library reload that follows must not throw
    /// it away: the next route is then one press away instead of a second handshake
    /// ("nach einer beendeten Fahrt muss die Verbindung zu den Devices bestehen bleiben").
    #[test]
    fn the_home_screen_takes_the_connection_back_when_a_ride_ends() {
        let (config, config_path, _library, _shelf) = scratch("hand-back");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.with_ble(None, None);

        // What a ride that ended with a live link hands over: nothing to reconnect, and the names it was
        // talking to, so the column does not read as "waiting" next to a connection that is up.
        let names = (
            Some("KICKR CORE 4711".to_string()),
            Some("H6M 12345".to_string()),
            None,
        );
        screen.adopt_hardware(None, None, &names);
        let connect = screen.connect.as_ref().expect("the column is still up");
        assert_eq!(
            connect.devices(),
            names,
            "the standing connection's devices are what the column shows"
        );

        // The reload that follows a ride refreshes the library and nothing else — the connection is the
        // app's, not the ride's.
        screen.reload();
        assert!(
            screen.connect.is_some(),
            "the library reload must not throw the connection away"
        );
    }

    /// The hardware is woken on the **Connect button**, not by picking a route: the trainer and the
    /// remote belong to the rider until they say otherwise — the trainer may be paired to the Wahoo app,
    /// the remote to a phone — so a highlight on a row must not take them.
    #[test]
    fn a_picked_route_does_not_connect_on_its_own() {
        let (config, config_path, _library, _shelf) = scratch("connect-on-demand");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.with_ble(Some(25.0), None);
        assert!(
            screen.connect.is_some(),
            "the panel stands there before anything is connected, saying there is nothing yet"
        );

        screen.take_route(Choice::Profile(crate::profiles::shipped()[0].clone()));
        assert!(
            screen.session.is_none(),
            "picking a route does not wake the radio: that is the Connect button's job"
        );

        // And the toggle stays harmless without hardware: a synthetic ride has nothing to connect.
        screen.toggle_connection();
        assert!(screen.session.is_none(), "no session for a synthetic ride");
        assert!(screen.connect.is_some(), "and the panel stays up");
    }

    /// The connection test below is about what the column *says*; this one is about where it says it: the
    /// line under the rows keeps the **page's own padding** and gets air above it ("im Connect Panel:
    /// 'nothing connected yet - press Connect' steht der Text zu nah an der linken Linie - füge das padding
    /// hinzu und gleich noch einen Abstand nach oben"). Flush against the panel's edge it reads as if it had
    /// fallen out of the layout, and the air separates the comment from the row it is about.
    #[test]
    fn the_columns_note_is_inset_like_its_rows_and_keeps_air_above() {
        use crate::ui::style::PAGE_PAD;

        let (config, config_path, _library, _shelf) = scratch("connect-note");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // The column as the Connect button leaves it before anything has answered: no session and no device,
        // which is exactly the state that line is about (`connected()` is false, so it is drawn).
        screen.connect = Some(Connect::new(None, None));
        let width = 1440.0;

        let ctx = crate::ui::style::headless_context();
        let frame = |screen: &mut StartScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(width, 900.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            output
        };
        let _ = frame(&mut screen);
        let output = frame(&mut screen);
        let text = |needle: &str| -> (egui::Pos2, egui::Vec2) {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text() == needle => {
                        Some((text.pos, text.galley.size()))
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{needle} was not drawn"))
        };

        // The column's own content — its heading and its rows — starts at the page's padding inside the
        // panel; the note has to land on the same edge as the heading ("füge das padding hinzu").
        let (head_at, _) = text("CONNECTION");
        let (note_at, _) = text("nothing connected yet");
        assert!(
            (note_at.x - head_at.x).abs() < 1.5,
            "the note keeps the same inset as the rest of the column: {} against {}",
            note_at.x,
            head_at.x
        );
        // And it keeps air above the row it comments on, on top of that inset.
        let (row_at, row_size) = text("Shifter");
        let gap = note_at.y - (row_at.y + row_size.y);
        assert!(
            gap > PAGE_PAD,
            "the note hangs {gap} px under the rows, which is not the air that was asked for (at least {PAGE_PAD})"
        );
    }

    /// The connection is the start screen's business now ("baue auf die Startseite den Verbindungsteil"):
    /// picking a route opens it, the block is drawn on the home screen, and the marker that says the
    /// hardware is in sits **with** the Start button. A synthetic ride needs no hardware, which is also
    /// the cheap way to pin the marker without a radio in the test.
    #[test]
    fn the_connection_is_the_start_screens_business_and_the_button_says_ready() {
        let (config, config_path, _library, _shelf) = scratch("connection");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.with_ble(Some(25.0), None);
        screen.take_route(Choice::Profile(crate::profiles::shipped()[0].clone()));

        let connect = screen
            .connect
            .as_ref()
            .expect("picking a route opens the connection");
        assert!(connect.ready(), "a synthetic ride needs no hardware");
        assert!(screen.session.is_none(), "and no radio is opened for it");

        let ctx = crate::ui::style::headless_context();
        let frame = |screen: &mut StartScreen| {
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
            output
        };
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        let output = frame(&mut screen);
        assert!(
            says(&output, "CONNECTION"),
            "the block is on the home screen"
        );
        assert!(
            says(&output, "simulated ride"),
            "and it says the ride is synthetic instead of waiting for devices that never come"
        );
        assert!(
            says(&output, "ready"),
            "the marker stands with the Start button: the hardware is in"
        );
    }

    /// The ride list is reachable from the home screen — "Die History sollte auch aus der Startseite
    /// heraus per Button anzeigbar sein" — by the button and by `h`, and a row picked there **is a route**:
    /// it comes back to the home screen, is named there, and the ride begins on the amber button, which
    /// asks ("jetzt starten? -> OK"). Picking a route and starting one are the same two steps on every way
    /// to a route, so a list that was clicked never begins a ride by itself.
    #[test]
    fn the_start_screen_opens_the_history_and_takes_a_route_from_it() {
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
        // A screen that can begin a ride: the button only exists when the hardware is in.
        screen.with_ble(Some(25.0), None);
        let ctx = crate::ui::style::headless_context();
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
            "the home screen offers the ride list"
        );

        // `h` opens it, and the table is what is drawn — not the home screen.
        let (_, _) = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_some(), "h opens the ride list");
        let (_, output) = frame(&mut screen, vec![]);
        assert!(says(&output, "distance"), "the table's headings are drawn");
        assert!(
            !says(&output, "Start ride"),
            "and the home screen is not: the list is in its place"
        );

        // Enter on a row does not start anything: the route is taken over to the home screen and named
        // there — the same two steps as a picker, so every way to a route behaves alike.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(
            action,
            StartAction::None,
            "a picked row does not start a ride by itself"
        );
        assert!(
            screen.dialog.is_none(),
            "and nothing is asked here: the ride is started on the home screen"
        );
        assert!(screen.history.is_none(), "the list is gone: we are home");
        let (_, output) = frame(&mut screen, vec![]);
        assert!(
            says(&output, "Somewhere"),
            "and the home screen names the route the row stood for"
        );
        assert!(says(&output, "Start ride"), "with the way to begin it");

        // Starting it there rides it: the ride is on the ride's own file — the route that was ridden — and
        // nothing asks a second time ("Bestätigungsdialog beim Start kann raus").
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(
            action,
            StartAction::Ride(rides.join("ride-1.tcx"), screen.resistance())
        );
        assert!(screen.dialog.is_none(), "and nothing was asked");
        assert_eq!(
            screen.choice,
            Some(Choice::RideFile {
                path: rides.join("ride-1.tcx"),
                name: "Somewhere".to_string(),
            }),
            "the route that was picked is still the route"
        );

        // Opening the list again and leaving it with `h` keeps it, and leaves the ride to be had.
        let (_, _) = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_some(), "`h` opens the list again");
        let (_, _) = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_none(), "and `h` gets back home");
        let (_, output) = frame(&mut screen, vec![]);
        assert!(
            says(&output, "Start ride"),
            "where the ride is still waiting to be started"
        );
    }

    #[test]
    /// Uploading a ride from the archive: the row's own button, the box that names the ride, and the job
    /// that leaves for the worker — with the ride's **own files** in it, so the answer can mark them.
    ///
    /// What it does not do is upload anything: the work is the worker's ([`crate::strava`]), and this is
    /// the screen's whole part of it — ask, and hand over.
    fn a_ride_is_uploaded_from_its_own_row_after_a_box_that_names_it() {
        let (config, config_path, _library, _shelf) = scratch("upload");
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
        screen.with_ble(Some(25.0), None);
        let ctx = crate::ui::style::headless_context();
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
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };
        let press = |at: egui::Pos2, pressed: bool| {
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }]
        };

        // `h` opens the archive, and the ride's own upload button stands at the end of its row.
        let (_, _) = frame(
            &mut screen,
            vec![egui::Event::Key {
                key: egui::Key::H,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
        );
        let (_, output) = frame(&mut screen, vec![]);
        // The row's own buttons: the square plates, left to right — the upload first, then the picture,
        // then the delete. The manual square waits for the API switch to go off.
        let squares = row_buttons(&output);
        assert_eq!(squares.len(), 3, "one ride, three squares: {squares:?}");
        let at = squares[0].center();

        let (_, _) = frame(&mut screen, vec![egui::Event::PointerMoved(at)]);
        let (_, _) = frame(&mut screen, press(at, true));
        let (action, _) = frame(&mut screen, press(at, false));
        assert_eq!(
            action,
            StartAction::None,
            "pressing it asks; nothing is handed over yet"
        );

        // The box is up, and it names the ride of the row that was pressed — the words the row itself shows.
        let (_, output) = frame(&mut screen, vec![]);
        assert!(
            says(&output, "Upload this ride to Strava?"),
            "the box asks before anything leaves"
        );
        assert!(
            says(&output, "Somewhere"),
            "and it names the ride: what a rider pressed is one row of identical-looking rows"
        );
        assert!(
            says(&output, "Cancel"),
            "with a way out that is not the affirmative one"
        );

        // The way out uploads nothing.
        let (action, _) = frame(&mut screen, press(at, false));
        assert_eq!(action, StartAction::None, "the way out is not an upload");

        // And the yes hands the ride over: its own file to upload, its own record to mark afterwards.
        let (action, _) = frame(
            &mut screen,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::default(),
            }],
        );
        let StartAction::Strava(crate::strava::Job::Upload {
            client,
            sidecar,
            tcx,
            name,
            external_id,
        }) = action
        else {
            panic!("the answer to the box is the ride, ready for the worker: {action:?}");
        };
        assert_eq!(sidecar, rides.join("ride-1.meta.json"));
        assert_eq!(tcx, rides.join("ride-1.tcx"), "the file the recorder wrote");
        assert_eq!(name, "Somewhere", "what the activity is to be called");
        assert_eq!(external_id, "rustbike-ride-1");
        assert_eq!(
            client.token_path,
            config.data_dir().join("strava-token.json"),
            "the token lives beside the rides, not in the config"
        );
        assert_eq!(
            client.client_id, config.strava.client_id,
            "and the connection is the one the config names"
        );
    }

    /// A button's label says what it does and nothing else: the key it also answers to is in its **tooltip**.
    ///
    /// The label half is read off the drawn frame. The tooltip itself is **not**: egui opens one only after the
    /// pointer has *rested* on the widget, and a headless frame of this screen never got there (a plain button
    /// in the same harness does — something about this page's panel and scroll area keeps the hover from
    /// registering, which is worth a look and was not worth blocking this on). Pinned instead is the wording
    /// [`crate::ui::style::shortcut`] produces, so the two halves cannot drift apart; how it *looks* is a
    /// rider's eye.
    #[test]
    fn a_buttons_key_is_in_its_tooltip_and_not_in_its_label() {
        let (config, config_path, _library, _shelf) = scratch("shortcut-tip");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // The app always tells the screen how a ride is launched, and that is what builds the columns —
        // including the Connect button, which lives in the connection column now. Without it there is no
        // column to read a label from.
        screen.with_ble(None, None);
        let ctx = crate::ui::style::headless_context();
        let frame = |screen: &mut StartScreen, events: Vec<egui::Event>, time: f64| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1440.0, 900.0),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        // The foot is a panel, and a panel is laid out from the height it had **last** frame — so what is read
        // here is the frame after that settling.
        let _ = frame(&mut screen, vec![], 0.0);
        let shapes = frame(&mut screen, vec![], 0.1);
        let drawn: Vec<String> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();

        // The labels: what each button does, and no key beside it.
        // "Start ride" is not among them: it is drawn only while the hardware is in, which is another test's
        // subject. What is here is every label this screen draws without a radio.
        for label in [
            "Connect",
            "Quit",
            "Config",
            "Real route",
            "Virtual route",
            "History",
        ] {
            assert!(
                drawn.iter().any(|text| text == label),
                "{label:?} is the label now: {drawn:?}"
            );
        }
        assert!(
            !drawn
                .iter()
                .any(|text| text.ends_with("(o)") || text.ends_with("(esc)")),
            "and no label carries its key: {drawn:?}"
        );

        // The key's wording, from its one owner.
        assert_eq!(crate::ui::style::shortcut_text("o"), "Key: o");
        assert_eq!(crate::ui::style::shortcut_text("Enter"), "Key: Enter");
    }

    /// Opening the ride list says **nothing** on the screen.
    ///
    /// The list is its own answer, the caption above the table counts it, and where the files live is the
    /// settings page's business. It used to announce itself with „history: 93 ride(s) in
    /// /home/tobias/.local/share/rustbike/rides" — and that line was still standing in this foot after a detour
    /// through the settings page, which is the report this test is here for. A **fault** (`cannot read the
    /// history: …`) does reach the screen: there is then nothing to look at.
    #[test]
    fn opening_the_ride_list_says_nothing_on_the_screen() {
        let (config, config_path, _library, _shelf) = scratch("history-quiet");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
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
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1440.0, 900.0),
                    )),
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
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        // `h` opens the list: it may not say anything about itself on the way.
        let output = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_some(), "`h` opens the list");
        assert!(
            !says(&output, "history:"),
            "the list does not announce itself on its own page"
        );

        // And the foot is just as quiet back on the home screen — the settings page may be visited from there.
        let _ = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_none(), "`h` gets back home");
        let output = frame(&mut screen, vec![]);
        assert!(
            !says(&output, "history:") && !says(&output, ".local/share"),
            "nor on the home screen after coming back from it",
        );
    }

    /// Leaving the app is **asked**, not done: `esc` and `q` raise "Quit rustbike?" and only the
    /// affirmative answer leaves — "Wirklich beenden?". While the box is up the screen behind it does not
    /// act on the same key, which is why the box takes it out of the frame's input.
    #[test]
    fn quitting_the_app_is_a_question_rather_than_a_key() {
        let (config, config_path, _library, _shelf) = scratch("quit-ask");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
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

    /// An import answers with a box, and the line stays on the screen afterwards: a rider who asked for
    /// it is owed an answer bigger than a corner — "Strecke gespeichert". It lives on the settings page
    /// now ("Der Punkt importieren soll in die Konfigurationsseite"), which asks for it and leaves the
    /// work here.
    #[test]
    fn an_import_says_so_in_a_box_and_in_the_foot() {
        let (config, config_path, _library, shelf) = scratch("import-box");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
        // Tall on purpose: the whole settings form has to be drawn, and its *Routes* group — where the
        // import button lives now — sits far down a scrolling page.
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1400.0, 4000.0));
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
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        // `i` on the home screen imports nothing: that lives on the config page (and it is the one thing
        // there that needs a window of its own, see below).
        let _ = frame(&mut screen, key(egui::Key::I));
        assert!(screen.dialog.is_none(), "i alone does not import any more");
        assert!(screen.library.is_empty(), "and the library is still empty");
        let _ = frame(&mut screen, key(egui::Key::C));
        assert!(screen.settings.is_some(), "c opens the config page");

        // The page carries the import as a **button in its Routes area**, beside how many routes the
        // library holds. The page shows one area at a time, so the menu's own *Routes* item is pressed
        // first — the button is under it. Pressing the button (or `i`) goes on to the desktop's own file
        // dialog, and **no test can press that**: the work behind it is driven by hand here, and the
        // directory the rider picks is the rider's to check.
        for _ in 0..2 {
            let _ = frame(&mut screen, vec![]);
        }
        let output = frame(&mut screen, vec![]);
        let routes_area = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "ROUTES" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("the menu names every area");
        let menu_click = |pressed| {
            vec![egui::Event::PointerButton {
                pos: routes_area,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(routes_area)]);
        let _ = frame(&mut screen, menu_click(true));
        let _ = frame(&mut screen, menu_click(false));
        let output = frame(&mut screen, vec![]);
        assert!(says(&output, "Import routes"), "the button is on the page");
        assert!(
            says(&output, "no routes yet"),
            "with what the library holds"
        );

        screen.import_from(&shelf);
        assert!(screen.dialog.is_some(), "the import answers");
        assert_eq!(screen.library.routes.len(), 1, "and the file is in");
        let _ = frame(&mut screen, vec![]);
        let output = frame(&mut screen, vec![]);
        assert!(says(&output, "route saved"), "and says what happened");
        assert!(
            !says(&output, "no routes yet"),
            "and the page counts the library it just filled"
        );
        assert!(says(&output, "1 route"), "one route, not none");
        // The record stays as the screen's status line, in the one small line every page keeps in that
        // corner — the config page's own foot is about the file it writes.
        assert!(
            screen
                .status
                .as_deref()
                .is_some_and(|line| line.contains("imported 1 route(s)")),
            "status: {:?}",
            screen.status
        );
        // And it is on the home screen's foot once the rider goes back: the box has to be answered
        // first (`esc` over a box answers the box), then `esc` leaves the page.
        let _ = frame(&mut screen, key(egui::Key::Enter));
        assert!(screen.dialog.is_none(), "the box is read");
        let _ = frame(&mut screen, key(egui::Key::Escape));
        assert!(screen.settings.is_none(), "and esc leaves the page");
        let output = frame(&mut screen, vec![]);
        assert!(
            says(&output, "imported 1 route(s)"),
            "the home screen keeps the line"
        );
    }

    /// Deleting a ride out of the archive: `h` opens the list, `d` **asks**, and only the answer deletes —
    /// and then the whole ride goes (the ride, its record and its journal), not just the file a rider can
    /// see. The list is read again afterwards, because the sidecars *are* the index, so the files going away
    /// is what "deleted" means; the page reports which ride it was, and the way out of the box leaves every
    /// file where it is.
    #[test]
    fn deleting_a_ride_asks_first_and_takes_the_whole_ride() {
        let (config, config_path, _library, _shelf) = scratch("history-delete");
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).unwrap();
        let route = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/route.gpx");
        // Two rides, so that "gone" and "still there" can both be checked.
        for (stem, name, started) in [
            ("ride-1", "Somewhere", 1_700_000_000.0),
            ("ride-2", "Elsewhere", 1_700_000_100.0),
        ] {
            let mut meta = crate::record::RideMeta::new(
                "not-a-profile".into(),
                Some(name.into()),
                started,
                1.0,
                true,
                1200.0,
                100.0,
            );
            meta.distance_m = 12_400.0;
            std::fs::write(
                rides.join(format!("{stem}.meta.json")),
                serde_json::to_string(&meta).unwrap(),
            )
            .unwrap();
            std::fs::copy(&route, rides.join(format!("{stem}.tcx"))).unwrap();
            std::fs::write(rides.join(format!("{stem}.jsonl")), "{}\n").unwrap();
        }
        let all = |stem: &str| -> Vec<bool> {
            [".tcx", ".meta.json", ".jsonl"]
                .iter()
                .map(|suffix| rides.join(format!("{stem}{suffix}")).exists())
                .collect()
        };

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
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
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };

        let _ = frame(&mut screen, key(egui::Key::H));
        assert!(screen.history.is_some(), "h opens the ride list");
        let _ = frame(&mut screen, vec![]);

        // The row's own **delete** asks: nothing is gone yet, and the box names the ride — a table of rides
        // looks alike. No key does it (there is no shortcut for either of the row's buttons).
        let _ = frame(&mut screen, key(egui::Key::D));
        assert!(
            screen.dialog.is_none(),
            "d is not a shortcut for the delete any more"
        );
        let output = frame(&mut screen, vec![]);
        // The delete: the last of the row's three squares (upload, picture, delete); the manual square waits
        // for the API switch to go off.
        let at = row_buttons(&output)[2].center();
        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(at)]);
        let press = |pressed| {
            vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let _ = frame(&mut screen, press(true));
        let _ = frame(&mut screen, press(false));
        assert!(screen.dialog.is_some(), "the row's own delete asks first");
        let _ = frame(&mut screen, vec![]);
        let output = frame(&mut screen, vec![]);
        assert!(says(&output, "Delete this ride?"), "the box asks");
        assert!(says(&output, "Elsewhere"), "and names the ride it means");
        assert!(
            says(&output, "Delete"),
            "with the two answers of a question"
        );
        assert_eq!(all("ride-2"), vec![true, true, true], "and deletes nothing");

        // The way out leaves every file where it is.
        let _ = frame(&mut screen, key(egui::Key::Escape));
        assert!(screen.dialog.is_none(), "escape reads the box away");
        assert_eq!(
            all("ride-2"),
            vec![true, true, true],
            "and the ride is untouched"
        );

        // Asked again — the row's own button, since no key asks for it — and answered: the whole ride goes.
        let output = frame(&mut screen, vec![]);
        // The delete again: the last square of the row (upload, picture, delete).
        let at2 = row_buttons(&output)[2].center();
        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(at2)]);
        let _ = frame(
            &mut screen,
            vec![egui::Event::PointerButton {
                pos: at2,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
        );
        let _ = frame(
            &mut screen,
            vec![egui::Event::PointerButton {
                pos: at2,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        );
        let _ = frame(&mut screen, key(egui::Key::Enter));
        assert!(screen.dialog.is_none(), "the answer closes the box");
        assert_eq!(all("ride-2"), vec![false, false, false], "the ride is gone");
        assert_eq!(
            all("ride-1"),
            vec![true, true, true],
            "and the other ride is not"
        );

        // The page says which one went, and the caption counts what is left.
        let _ = frame(&mut screen, vec![]);
        let output = frame(&mut screen, vec![]);
        assert!(says(&output, "deleted"), "the list reports the deletion");
        assert!(says(&output, "Elsewhere"), "naming the ride: it is gone");
        assert!(says(&output, "1 rides"), "and the caption counts one");
    }

    /// The row's **picture** square draws the ride's card and says where it landed — and it is **not** a
    /// question: nothing is changed and nothing leaves the machine, so no box stands between the press and
    /// the file. What the press does *not* do here is the launch under it (`crate::desktop` starts nothing
    /// under a test), which is why this can be driven at all.
    ///
    /// And where the ride has an activity, the **page** goes along: the address of that activity's edit page
    /// is in the line, which is the whole of what the rider asked for — the file selected in the file manager
    /// and the Media box already open in front of him.
    #[test]
    fn the_picture_square_draws_the_card_of_that_ride() {
        let (config, config_path, _library, _shelf) = scratch("history-picture");
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).unwrap();
        let stem = "ride-9";
        let mut meta = crate::record::RideMeta::new(
            "not-a-profile".into(),
            Some("Somewhere".into()),
            1_700_000_000.0,
            1.0,
            true,
            1_200.0,
            100.0,
        );
        meta.distance_m = 1_200.0;
        meta.duration_s = 600.0;
        std::fs::write(
            rides.join(format!("{stem}.meta.json")),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        // A journal the card can be drawn from: five samples up a small hill.
        let journal = (0..=4)
            .map(|step| {
                let gone = step as f64 / 4.0;
                serde_json::json!({
                    "wall_s": gone * 600.0,
                    "elapsed_s": gone * 600.0,
                    "distance_m": gone * 1_200.0,
                    "lat": null,
                    "lon": null,
                    "elevation_m": 100.0 + gone * 50.0,
                    "gradient_real_pct": 3.0,
                    "gradient_ridden_pct": 3.0,
                    "speed_kmh": 24.0,
                    "power_w": 200,
                    "cadence_rpm": 85.0,
                    "heart_rate_bpm": 140,
                    "paused": false
                })
                .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(rides.join(format!("{stem}.jsonl")), journal).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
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
        let _ = frame(&mut screen, key(egui::Key::H));
        let output = frame(&mut screen, vec![]);
        let squares = row_buttons(&output);
        assert_eq!(squares.len(), 3, "one ride, three squares: {squares:?}");

        // The picture: the second of the row's three squares (upload, picture, delete).
        let at = squares[1].center();
        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let _ = frame(
                &mut screen,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                }],
            );
        }
        assert!(
            screen.dialog.is_none(),
            "a picture is drawn, not asked about"
        );
        let path = config.export_dir().join(format!("{stem}.png"));
        assert!(path.exists(), "the card is at {}", path.display());
        let image = image::open(&path).expect("a readable PNG");
        assert_eq!(
            (image.width(), image.height()),
            (crate::card::WIDTH, crate::card::HEIGHT),
            "the card's own size"
        );

        // And the line in the foot says which ride it was, and where the file is.
        let _ = frame(&mut screen, vec![]);
        assert!(
            screen
                .status
                .as_deref()
                .is_some_and(|line| line.contains("Somewhere") && line.contains("picture")),
            "status: {:?}",
            screen.status
        );
        assert!(
            !screen
                .status
                .as_deref()
                .is_some_and(|line| line.contains("strava.com")),
            "a ride Strava has not seen has no page of its own: nothing is opened for it — status: {:?}",
            screen.status
        );

        // Once Strava has it, the same press opens the activity's own page as well: the id the upload
        // answered with is the address of the page the **Media** box sits on.
        crate::history::mark_uploaded(
            &rides.join(format!("{stem}.meta.json")),
            Some(20_899_851_076),
            1_700_000_500.0,
        )
        .expect("mark it");
        screen.reload_history();
        let output = frame(&mut screen, vec![]);
        let squares = row_buttons(&output);
        assert_eq!(squares.len(), 3, "still one ride, three squares");
        let at = squares[1].center();
        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let _ = frame(
                &mut screen,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::default(),
                }],
            );
        }
        let _ = frame(&mut screen, vec![]);
        assert!(
            screen.status.as_deref().is_some_and(
                |line| line.contains("https://www.strava.com/activities/20899851076/edit")
            ),
            "the activity's page goes along with the picture — status: {:?}",
            screen.status
        );
        assert!(
            screen.dialog.is_none(),
            "and it is still drawn rather than asked about"
        );
    }

    /// The **manual** square hands the ride's own file over **without the API**: the file appears in the file
    /// manager and Strava's own upload page opens. No request is made, so the line has to say out loud that the
    /// app will not know whether the ride arrived — and what it does write is only the local note that the
    /// hand-over happened, so the row stops offering it and the API upload can warn first.
    ///
    /// What the press does *not* do here is the two launches under it (`crate::desktop` starts nothing under a
    /// test — the one edge no test touches); what a test can hold is the line the rider reads, that the ask
    /// carried the ride's own file, and the note in the sidecar.
    #[test]
    fn the_manual_square_hands_the_file_over_without_the_api() {
        // The manual square is the fallback for a rider without an API application: the switch that
        // offers the API upload is off, and that is where the square is shown.
        let (mut config, config_path, _library, _shelf) = scratch("history-manual");
        config.strava.enabled = false;
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).unwrap();
        let stem = "ride-9";
        let mut meta = crate::record::RideMeta::new(
            "not-a-profile".into(),
            Some("Somewhere".into()),
            1_700_000_000.0,
            1.0,
            true,
            1_200.0,
            100.0,
        );
        meta.distance_m = 1_200.0;
        meta.duration_s = 600.0;
        std::fs::write(
            rides.join(format!("{stem}.meta.json")),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
        // The ride's own file, the one the API upload would have sent: a document is enough, nothing reads it.
        let tcx = rides.join(format!("{stem}.tcx"));
        std::fs::write(&tcx, "<TrainingCenterDatabase />").unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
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
        let press_at = |screen: &mut StartScreen, at: egui::Pos2| {
            let _ = frame(screen, vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                let _ = frame(
                    screen,
                    vec![egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::default(),
                    }],
                );
            }
        };

        let _ = frame(&mut screen, key(egui::Key::H));
        let output = frame(&mut screen, vec![]);
        let squares = row_buttons(&output);
        assert_eq!(squares.len(), 3, "one ride, three squares: {squares:?}");
        // With the API upload switched off, the manual hand-off is the first square (manual, picture,
        // delete).
        let at = squares[0].center();
        press_at(&mut screen, at);
        let _ = frame(&mut screen, vec![]);

        assert!(
            screen.dialog.is_none(),
            "handing a file over is not a question: nothing is changed and nothing is sent"
        );
        let line = screen.status.clone().unwrap_or_default();
        assert!(
            line.contains("https://www.strava.com/upload/select"),
            "the upload page is the one it opens: {line}"
        );
        assert!(
            line.contains(&tcx.display().to_string()),
            "and the line names the file that was shown: {line}"
        );
        assert!(
            line.contains("cannot tell"),
            "with the honest half: this app cannot tell whether it arrived — {line}"
        );
        assert!(!screen.status_is_error, "and it is no fault of the app");

        // What the press leaves behind is a note in the ride's own sidecar — about the app's act, and nothing
        // about Strava: no request was made, so no answer could say the ride arrived.
        let meta: crate::record::RideMeta = serde_json::from_str(
            &std::fs::read_to_string(rides.join(format!("{stem}.meta.json"))).unwrap(),
        )
        .unwrap();
        assert!(
            meta.handed_over.is_some(),
            "the hand-over is written down, so the row stops offering it"
        );
        assert!(
            meta.strava.is_none(),
            "but nothing is claimed about Strava — no upload id, no tick"
        );

        // And the row now knows it: the square is quiet and asks nothing a second time.
        let output = frame(&mut screen, vec![]);
        let squares = row_buttons(&output);
        assert_eq!(squares.len(), 3, "the square stays in the row: {squares:?}");
        press_at(&mut screen, squares[0].center());
        let _ = frame(&mut screen, vec![]);
        assert!(
            screen.dialog.is_none(),
            "a ride already handed over is not asked about twice"
        );

        // A ride whose file is gone says so instead of opening a file manager on nothing — reached directly,
        // because the row no longer offers the square once the hand-over is noted.
        std::fs::remove_file(&tcx).unwrap();
        screen.hand_over(&rides.join(format!("{stem}.meta.json")), &tcx, "Somewhere");
        let line = screen.status.clone().unwrap_or_default();
        assert!(
            line.contains("gone"),
            "the missing file is reported: {line}"
        );
        assert!(screen.status_is_error, "as the fault it is");
    }

    /// Saving on the settings page answers in a **box** — the file's path, and what was written into it —
    /// and the page's foot carries neither any more ("bei klick auf Save-Button soll diese Info in einer
    /// Dialogbox erscheinen", "der Text ... kann ganz raus"). Both ways in are walked here, `s` and the
    /// page's own Save button: they end in the one call now, and a rider may use either.
    #[test]
    fn saving_the_settings_answers_in_a_box() {
        let (config, config_path, _library, _shelf) = scratch("settings-save-box");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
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
        let says = |output: &egui::FullOutput, needle: &str| {
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text.galley.text().contains(needle),
                _ => false,
            })
        };
        let file = config_path.display().to_string();

        // `c` opens the page; its foot is a panel, so it settles over a few frames.
        let _ = frame(&mut screen, key(egui::Key::C));
        for _ in 0..3 {
            let _ = frame(&mut screen, vec![]);
        }
        assert!(screen.settings.is_some(), "the page is up");
        assert!(screen.dialog.is_none(), "and nothing has been answered yet");

        // `s` — a save that had nothing to write still answers, and the box names the file.
        let _ = frame(&mut screen, key(egui::Key::S));
        assert!(screen.dialog.is_some(), "s answers");
        let _ = frame(&mut screen, vec![]);
        let output = frame(&mut screen, vec![]);
        assert!(says(&output, "Nothing to save"), "the box has its title");
        assert!(says(&output, &file), "and it names the file: {file}");
        assert!(says(&output, "OK"), "and one button to read it");
        // News, not a question: `enter` reads it, and the page is still there behind it.
        let _ = frame(&mut screen, key(egui::Key::Enter));
        assert!(screen.dialog.is_none(), "the box is read");
        assert!(screen.settings.is_some(), "and the page is still open");

        // The page's own button is the second way in, and it ends in the same box.
        let output = frame(&mut screen, vec![]);
        let save = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Save" => Some(text.pos),
                _ => None,
            })
            .expect("the Save button is drawn");
        let at = save + egui::vec2(4.0, 4.0);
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
        let _ = frame(&mut screen, click(false));
        assert!(screen.dialog.is_some(), "the button answers too");
        let _ = frame(&mut screen, vec![]);
        let output = frame(&mut screen, vec![]);
        assert!(says(&output, "Nothing to save"), "with the same box");
        // The small print that used to stand under the buttons is gone: the path is the box's business.
        assert!(
            !says(&output, "only what you change is written"),
            "the foot's small print is gone"
        );
    }

    /// The headings of the list are **white**, like the settings page's group headings — same words at
    /// the same weight as the labels under them read as one more label.
    #[test]
    fn the_headings_of_the_list_are_white() {
        let (config, config_path, _library, _shelf) = scratch("headings");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let mut output = crate::ui::style::headless_context().run_ui(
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
        for title in ["ROUTE", "SURFACE"] {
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
    /// The page's own controls sit above them, and the strip is reserved before the content, so a long
    /// list scrolls under nothing.
    #[test]
    fn the_start_screens_foot_carries_only_its_status() {
        let (config, config_path, _library, _shelf) = scratch("footnote");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.say("disconnected".to_string());
        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        // The foot is laid out from its height last frame, so the screen asks for the frame that settles
        // it — asserted, because without it the first frame on an idle screen is what a rider would see.
        let ctx = crate::ui::style::headless_context();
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
        // The status is what this foot carries, and it keeps the shape the other two lines had.
        let starts = "disconnected";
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

        // And the keys line and the paths line are really gone ("kann Raus - ist nicht immer wahr und jetzt
        // unnötig"): a keys line cannot be true any more (it names a Start button that only exists while
        // the hardware is in) and where the library lives is the Config page's business.
        for gone in ["r real route", "library:", "esc quit"] {
            assert!(
                !output.shapes.iter().any(|clipped| matches!(
                    &clipped.shape,
                    egui::Shape::Text(text) if text.galley.text().starts_with(gone)
                )),
                "{gone:?} is still drawn in this screen's foot"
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
        let ctx = crate::ui::style::headless_context();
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

        let ctx = crate::ui::style::headless_context();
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

    /// Each picker lists its **own** library and nothing else: the built-in sessions behind "Virtual
    /// route", the rider's files behind "Real route". Picking on one of them records a choice the other
    /// cannot hold, which is what makes the home screen able to name what was picked.
    #[test]
    fn each_picker_lists_its_own_library() {
        let (config, config_path, library, _) = scratch("rows");
        std::fs::write(library.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);

        assert_eq!(
            screen.picker_len(Kind::Virtual),
            crate::profiles::shipped().len()
        );
        assert_eq!(screen.picker_len(Kind::Real), 1, "the one file is there");

        screen.open_picker(Kind::Virtual);
        assert_eq!(screen.picker, Some(Kind::Virtual));
        assert_eq!(screen.cursor(Kind::Virtual), 0, "the first session");
        screen.choose(Kind::Virtual);
        assert_eq!(
            screen.choice,
            Some(Choice::Profile(crate::profiles::shipped()[0].clone())),
            "a virtual pick is a session"
        );
        assert!(screen.picker.is_none(), "and it goes back home with it");

        screen.open_picker(Kind::Real);
        assert_eq!(screen.cursor(Kind::Real), 0, "the first readable file");
        screen.choose(Kind::Real);
        assert_eq!(
            screen.choice,
            Some(Choice::Library(0)),
            "a real pick is a file"
        );
        assert!(
            screen.choice_summary().starts_with("Loop"),
            "and the home screen can name it: {}",
            screen.choice_summary()
        );
    }

    /// A session is picked, not started: with nothing picked the screen refuses (`enter` and the amber
    /// button have nothing to ride), and once a session is picked it hands back a ride on it — no file,
    /// no path, nothing that can be unreadable.
    #[test]
    fn a_training_profile_starts_a_profile_ride() {
        let (config, config_path, _library, _shelf) = scratch("profile");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert_eq!(
            screen.choice, None,
            "nothing is picked when the window opens"
        );
        assert_eq!(
            screen.start(),
            StartAction::None,
            "and nothing picked is not a ride"
        );
        assert!(
            screen
                .status
                .as_deref()
                .is_some_and(|line| line.contains("pick a route")),
            "the screen says so: {:?}",
            screen.status
        );

        // `v` opens the sessions, `enter` takes the first one and comes back home.
        screen.open_picker(Kind::Virtual);
        screen.choose(Kind::Virtual);
        assert_eq!(
            screen.choice,
            Some(Choice::Profile(crate::profiles::shipped()[0].clone()))
        );

        match screen.start() {
            StartAction::Profile(profile, resistance) => {
                assert_eq!(profile.name, crate::profiles::shipped()[0].name);
                assert!((resistance.surface_pct - 1.2).abs() < 1e-9);
            }
            other => panic!("expected a profile ride, got {other:?}"),
        }
    }

    /// The library is empty until something is imported, import copies what is new, and the numbers come
    /// with it. What a picked route makes is a **ride** — the screen asks "Start now?" before it hands it
    /// out (see `the_list_asks_before_it_starts_a_ride`), which is what `start` is the inside of.
    #[test]
    fn importing_fills_the_screen_and_a_chosen_route_makes_a_ride() {
        let (config, config_path, _library, shelf) = scratch("choose");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert!(screen.library.is_empty(), "nothing is in the library yet");
        assert_eq!(screen.picker_len(Kind::Real), 0, "and nothing to pick");

        // The import itself, from the shelf the test keeps: the real path picks the directory in the
        // desktop's dialog, which no test can press (see the import test above).
        screen.import_from(&shelf);
        assert_eq!(screen.library.routes.len(), 1);
        let entry = &screen.library.routes[0];
        assert_eq!(entry.name, "Loop");
        assert!(entry.distance_m.unwrap() > 2000.0);
        // The picker of the rider's own routes is left on the file the import brought in.
        let path = entry.path.clone();
        assert_eq!(
            screen.file_at(screen.cursor(Kind::Real)).map(|r| &r.path),
            Some(&path),
            "the imported file is where the picker stands"
        );
        let status = screen.status.clone().expect("a line about the import");
        assert!(status.contains("imported 1 route(s): loop.gpx"), "{status}");

        // Picking it and starting it: the ride is on that file, with the surface's resistance.
        screen.open_picker(Kind::Real);
        screen.choose(Kind::Real);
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

    /// Picking a route — a built-in session or one of the rider's own — and *then* starting it **asks**
    /// first, exactly like picking a ride out of the history: `Start now?` with the route it is about,
    /// `OK` / `Cancel`, and only the affirmative answer starts the ride. Nothing picked is not a ride at
    /// all, so the home screen's amber button and `enter` have nothing to ask about.
    #[test]
    fn enter_starts_the_ride_that_was_picked() {
        let (config, config_path, _library, shelf) = scratch("ask-start");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // A screen that can begin a ride: the button only exists when the hardware is in.
        screen.with_ble(Some(25.0), None);
        let ctx = crate::ui::style::headless_context();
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
        // Nothing is picked when the window opens, so there is nothing to start.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(action, StartAction::None, "nothing is picked yet");
        assert!(screen.dialog.is_none(), "and nothing is asked");

        // `v` opens the sessions; `enter` takes the first one and comes back home with it.
        let _ = frame(&mut screen, key(egui::Key::V));
        assert_eq!(screen.picker, Some(Kind::Virtual), "v opens the sessions");
        let _ = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(screen.picker, None, "enter takes the row and goes home");
        assert_eq!(
            screen.choice,
            Some(Choice::Profile(crate::profiles::shipped()[0].clone())),
            "the first session is what was taken"
        );

        // Starting it on the home screen starts it. The box that used to ask first is gone
        // ("Bestätigungsdialog beim Start kann raus"): what guards the start is the screen itself — a route
        // has to be picked, and the hardware has to be in — and a rider who pressed the amber button (or
        // `enter`, which the button names) has already decided.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        match action {
            StartAction::Profile(profile, resistance) => {
                assert_eq!(profile.name, crate::profiles::shipped()[0].name);
                assert!((resistance.surface_pct - 1.2).abs() < 1e-9);
            }
            other => panic!("expected the profile ride that was picked, got {other:?}"),
        }
        assert!(screen.dialog.is_none(), "and nothing was asked");
        assert!(screen.dialog.is_none(), "and the box is gone");

        // The same for one of the rider's own routes — after the import has had its say, since an import
        // answers with a box of its own.
        screen.import_from(&shelf);
        assert!(screen.dialog.is_some(), "the import answers");
        let _ = frame(&mut screen, key(egui::Key::Enter));
        assert!(screen.dialog.is_none(), "and its box is read");
        let _ = frame(&mut screen, key(egui::Key::R));
        assert_eq!(
            screen.picker,
            Some(Kind::Real),
            "r opens the rider's routes"
        );
        let _ = frame(&mut screen, key(egui::Key::Enter));
        assert_eq!(
            screen.choice,
            Some(Choice::Library(0)),
            "the file is picked"
        );

        // A file of the rider's is the same: `enter` rides it, and nothing asks a second time.
        let (action, _) = frame(&mut screen, key(egui::Key::Enter));
        match action {
            StartAction::Ride(path, resistance) => {
                assert!(path.ends_with("loop.gpx"), "{path:?}");
                assert!((resistance.surface_pct - 1.2).abs() < 1e-9);
            }
            other => panic!("expected a ride, got {other:?}"),
        }
        assert!(screen.dialog.is_none(), "and nothing was asked");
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

    /// A route the picker already knows is broken cannot be started — the screen says why instead of
    /// handing a broken file to the ride view. And the picker opens on the row that can be ridden: a
    /// fresh screen never lands on a route it cannot ride.
    /// The **view** is chosen here, before the ride, and the map is only offered where the route is a place.
    /// This is the screen's third decision beside the route and the surface: what the next hour looks like.
    #[test]
    fn the_view_is_chosen_on_the_home_screen_and_the_map_needs_a_place() {
        let (config, config_path, library, _) = scratch("view-choice");
        std::fs::write(library.join("a.gpx"), gpx("A")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert_eq!(
            screen.view(),
            View::Line,
            "with nothing picked there is no place, so no map"
        );
        assert!(!screen.has_place());

        // A built-in session: a generated line, no coordinates — the map cannot be drawn.
        screen.open_picker(Kind::Virtual);
        screen.set_cursor(Kind::Virtual, 0);
        screen.choose(Kind::Virtual);
        assert!(screen.choice.is_some(), "the session is picked");
        assert!(!screen.has_place(), "but it is not a place");
        assert_eq!(screen.view(), View::Line);

        // A file of the rider's: a place, so the config's own view — the map — is what the ride gets.
        screen.open_picker(Kind::Real);
        screen.choose(Kind::Real);
        assert!(screen.has_place());
        assert_eq!(screen.config().ui.view, View::Map);
        assert_eq!(screen.view(), View::Map);

        // Choosing the arcade view on the home screen puts it where the ride is built from: the screen owns
        // the config, and there is no second copy of the choice.
        screen.view = View::Arcade;
        screen.config.ui.view = View::Arcade;
        assert_eq!(screen.view(), View::Arcade);
        assert_eq!(screen.config().ui.view, View::Arcade);
    }

    /// A route file that carries a clock carries the day it was recorded and the time it took, and the picker
    /// draws both — "ist bei der realen route eine Fahrzeit enthalten? Diese könnten wir ja auch in der Zeile
    /// der Strecke anzeigen lassen. Und auch ein Datum, wenn es das gibt".
    ///
    /// The other half of the test is the absence: a file drawn by hand has no timestamps, so the column is
    /// not drawn at all rather than filled with dashes.
    #[test]
    fn a_route_with_a_clock_shows_when_it_was_ridden_and_how_long_it_took() {
        let (config, config_path, library, _) = scratch("route-clock");
        std::fs::copy(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/course.tcx"),
            library.join("Recorded.tcx"),
        )
        .unwrap();
        std::fs::write(library.join("Planned.gpx"), gpx("Planned")).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let recorded = screen
            .library
            .routes
            .iter()
            .position(|route| route.name == "Fixture Course")
            .expect("the recorded route (the file's own name wins over its stem)");
        assert!(
            screen.library.routes[recorded].duration_s.is_some(),
            "a TCX with trackpoint times carries its duration"
        );
        assert!(
            screen.library.routes[recorded].started_at.is_some(),
            "and the day it started"
        );
        let planned = screen
            .library
            .routes
            .iter()
            .position(|route| route.name.starts_with("Planned"))
            .expect("the drawn route");
        assert_eq!(
            screen.library.routes[planned].duration_s, None,
            "a drawn route has no time, and no time is invented for it"
        );

        // The columns of the picker, and what the first row of each kind says.
        let (columns, rows) = screen.picker_table(Kind::Real);
        let headings: Vec<&str> = columns.iter().map(|column| column.heading).collect();
        assert_eq!(
            headings,
            ["route", "when", "distance", "time", "up", "climbs"],
            "the day and the duration sit between the name and the numbers they belong to"
        );
        let date_cell = columns
            .iter()
            .position(|column| column.heading == "when")
            .unwrap();
        let time_cell = columns
            .iter()
            .position(|column| column.heading == "time")
            .unwrap();
        let duration = screen.library.routes[recorded].duration_s.unwrap();
        let started = screen.library.routes[recorded].started_at.unwrap();
        assert_eq!(
            rows[recorded].cells[date_cell],
            crate::history::format_started(started, crate::history::local_offset()),
            "the date is the ride's start, in the same format the ride list uses"
        );
        assert_eq!(
            rows[recorded].cells[time_cell],
            crate::units::Units::format_duration(duration),
            "the time is the file's own duration"
        );
        assert_eq!(
            rows[planned].cells[time_cell], "",
            "a route without a clock leaves the cell empty, it does not guess"
        );

        // And the heading is on the screen, in the weak colour, above the rows.
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |key: egui::Key| {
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
        let _ = frame(&mut screen, key(egui::Key::R));
        let output = frame(&mut screen, vec![]);
        let weak = egui::Visuals::dark().weak_text_color();
        for heading in ["when", "time"] {
            let drawn = output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => {
                    text.galley.text() == heading
                        && text.galley.job.sections[0].format.color == weak
                }
                _ => false,
            });
            assert!(drawn, "the \"{heading}\" heading is drawn as a heading");
        }
    }

    #[test]
    fn an_unreadable_route_is_refused_with_a_reason() {
        let (config, config_path, library, _) = scratch("broken");
        std::fs::write(library.join("broken.gpx"), "<gpx><trk>").unwrap();
        std::fs::write(library.join("good.gpx"), gpx("Good")).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert_eq!(screen.library.routes.len(), 2);
        screen.open_picker(Kind::Real);
        assert_eq!(
            screen.cursor(Kind::Real),
            1,
            "the picker opens on the readable route"
        );

        // Point it at the broken one and try to ride it.
        screen.set_cursor(Kind::Real, 0);
        assert!(screen.library.routes[0].error.is_some());
        screen.choose(Kind::Real);
        let action = screen.start();
        assert_eq!(action, StartAction::None);
        assert!(
            screen
                .status
                .as_deref()
                .unwrap_or("")
                .contains("cannot ride broken: unreadable"),
            "status: {:?}",
            screen.status
        );

        // Moving the cursor wraps nowhere: the ends stay where they are.
        screen.set_cursor(Kind::Real, 0);
        screen.move_cursor(Kind::Real, -1);
        assert_eq!(screen.cursor(Kind::Real), 0);
        screen.set_cursor(Kind::Real, screen.picker_len(Kind::Real) - 1);
        screen.move_cursor(Kind::Real, 1);
        assert_eq!(
            screen.cursor(Kind::Real),
            screen.picker_len(Kind::Real) - 1,
            "the last row is the last row"
        );
    }

    /// A double click on a row takes it the way `enter` does — in this list as well as in the ride list,
    /// because a mouse that works in one and not in the other cannot be trusted in either. One click only
    /// moves the cursor; taking a route is the second click (or `enter`), and it goes home with it.
    #[test]
    fn a_double_click_picks_a_row_the_way_enter_does() {
        let (config, config_path, _library, _shelf) = scratch("double-click");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let ctx = crate::ui::style::headless_context();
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

        // The sessions' rows are their pictures, in the order they are drawn — on the sessions' own
        // picker, which `v` opens.
        let _ = frame(&mut screen, key(egui::Key::V));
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
        assert_eq!(
            rows.len(),
            crate::profiles::shipped().len(),
            "one per session"
        );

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
        assert_eq!(
            screen.choice, None,
            "one click only moves the cursor: it takes nothing"
        );
        assert_eq!(screen.cursor(Kind::Virtual), 1, "and it moves it here");

        let _ = frame(&mut screen, vec![egui::Event::PointerMoved(at)]);
        let _ = frame(&mut screen, click(true));
        let _ = frame(&mut screen, click(false));
        assert_eq!(
            screen.choice,
            Some(Choice::Profile(crate::profiles::shipped()[1].clone())),
            "the second click takes the row, the way enter does"
        );
        assert_eq!(screen.picker, None, "and the screen is back home with it");
        // And the home screen names the route that was taken.
        let (_, output) = frame(&mut screen, vec![]);
        assert!(
            output.shapes.iter().any(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => text
                    .galley
                    .text()
                    .contains(crate::profiles::shipped()[1].name.as_str()),
                _ => false,
            }),
            "the home screen names what was picked"
        );
    }

    /// The foot holds two ways to act on this page — Choose and New route — and they are the **same size**:
    /// a second way that is half the height of the first reads as the second-class one.
    #[test]
    fn the_pickers_two_buttons_are_the_same_size() {
        let (config, config_path, _library, _shelf) = scratch("editor-button");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                crate::ui::style::padded(ui, |ui| {
                    let _ = screen.picker_ui(ui, Kind::Virtual);
                });
            },
        );
        output.textures_delta.clear();

        // The buttons of the foot: control tall, in the bottom strip of the page.
        let mut heights: Vec<f32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(plate)
                    if plate.rect.height() > 40.0
                        && plate.rect.min.y > 760.0
                        && plate.rect.width() < 300.0 =>
                {
                    Some(plate.rect.height())
                }
                _ => None,
            })
            .collect();
        heights.sort_by(|a, b| a.partial_cmp(b).unwrap());
        heights.dedup_by(|a, b| (*a - *b).abs() < 0.5);
        assert_eq!(
            heights.len(),
            1,
            "the buttons of the foot are one size: {heights:?}"
        );
        assert!(
            heights[0] > 40.0,
            "and a control tall, not a label: {heights:?}"
        );
    }

    /// Deleting a route asks **first**, and only the answer goes near the file — the words of the question
    /// name the route and say what will be gone.
    #[test]
    fn deleting_a_route_asks_before_the_file_goes() {
        let (config, config_path, _library, _shelf) = scratch("editor-delete");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);
        let before = screen.picker_len(Kind::Virtual);
        screen.set_cursor(Kind::Virtual, 2);
        let route = screen.profiles.get(2).expect("a route").clone();
        let path = route.path.clone();

        screen.ask_delete(Kind::Virtual, 2);
        assert!(path.exists(), "asking deletes nothing");
        let (dialog, ask) = screen.dialog.as_ref().expect("a question");
        assert!(
            matches!(ask, Ask::DeleteRoute { path: asked, .. } if asked == &path),
            "the box remembers which file it is about"
        );
        assert!(
            dialog.title() == "Delete route"
                && dialog.message().contains(&route.name)
                && dialog.message().contains(&path.display().to_string()),
            "the question names the route and the file: {:?}",
            dialog.message()
        );

        // The answer — the only thing that touches the file.
        screen.dialog = None;
        screen.delete_route(&path, &route.name);
        assert!(!path.exists(), "the confirmed answer deletes the file");
        assert_eq!(screen.picker_len(Kind::Virtual), before - 1);
        assert_eq!(
            screen.picker,
            Some(Kind::Virtual),
            "and the list stays open"
        );
        assert!(
            matches!(
                screen.dialog.as_ref().map(|(_, ask)| ask),
                Some(Ask::Nothing)
            ),
            "the answer is news"
        );
    }

    /// The picked route stands on the home screen as **its own shape** — the little picture of the route, in
    /// front of its name where the marker used to stand — and there is room under the line before the buttons
    /// that change it.
    #[test]
    fn the_picked_route_shows_its_own_picture() {
        let (config, config_path, _library, _shelf) = scratch("home-picture");
        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let pick = |screen: &mut StartScreen, name: &str| {
            let route = screen
                .profiles
                .iter()
                .find(|route| route.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .clone();
            screen.choice = Some(Choice::Profile(route.session().expect("a session").clone()));
        };
        pick(&mut screen, "Ramp 10 km");

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let frame = |screen: &mut StartScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        let picture_of = |shapes: &[egui::epaint::ClippedShape]| -> egui::Rect {
            let plates: Vec<egui::Rect> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(plate) if plate.fill == crate::ui::profile::PREVIEW_BG => {
                        Some(plate.rect)
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(
                plates.len(),
                1,
                "one picture on the home screen: {plates:?}"
            );
            plates[0]
        };
        let peak_of = |shapes: &[egui::epaint::ClippedShape], picture: egui::Rect| -> f32 {
            shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(column)
                        if column.rect.width() < 20.0
                            && column.rect.height() < picture.height()
                            && picture.contains(column.rect.center()) =>
                    {
                        Some(column.rect.height())
                    }
                    _ => None,
                })
                .fold(0.0_f32, f32::max)
        };

        let shapes = frame(&mut screen);
        let picture = picture_of(&shapes);
        let expected = egui::vec2(
            crate::ui::profile::PREVIEW.x * scale,
            crate::ui::profile::PREVIEW.y * scale,
        );
        assert!(
            (picture.size() - expected).length() < 1.5,
            "the picture is {:?}, expected {expected:?}",
            picture.size()
        );
        // The ramp's 10 % climb reaches up the picture; a 1 % line would barely leave the base.
        let ramp_peak = peak_of(&shapes, picture);
        assert!(
            ramp_peak > picture.height() * 0.6,
            "the climb is drawn: {ramp_peak:.1} of {:.1}",
            picture.height()
        );

        // The and the flat route's own picture is a low band: the line is the route's, not the app's.
        pick(&mut screen, "Flat 20 km");
        let shapes = frame(&mut screen);
        let flat_peak = peak_of(&shapes, picture_of(&shapes));
        assert!(
            flat_peak < ramp_peak / 2.0,
            "a flat route is a low band: {flat_peak:.1} against the ramp's {ramp_peak:.1}"
        );

        // Room under the route line: the buttons that change the route stand a gap below the words.
        pick(&mut screen, "Ramp 10 km");
        let shapes = frame(&mut screen);
        let line = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().contains("Ramp 10 km") => {
                    Some(text.pos.y + text.galley.size().y)
                }
                _ => None,
            })
            .expect("the route's own line");
        let next_button = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(plate)
                    if plate.fill == crate::ui::style::INK
                        && plate.rect.height() > 30.0
                        && plate.rect.min.y > line =>
                {
                    Some(plate.rect.min.y)
                }
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        assert!(
            next_button - line >= 10.0 * scale,
            "room under the route line: text ends {line:.1}, button starts {next_button:.1}"
        );
    }

    /// The route the marker stands on is drawn **big** above the foot: the row's thumbnail is a hint, the page
    /// says what the rider is about to ride. Moving the marker moves the picture.
    #[test]
    fn the_selected_route_is_drawn_big_above_the_foot() {
        let (config, config_path, _library, _shelf) = scratch("picker-strip");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);
        screen.set_cursor(Kind::Virtual, 0);

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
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
            output.shapes
        };

        // The big picture: the plate the app draws a route's shape on, at the height a page-wide picture has —
        // a row's thumbnail is 20 px tall, this is 110.
        let big = |shapes: &[egui::epaint::ClippedShape]| -> Vec<egui::Rect> {
            shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(plate)
                        if plate.fill == crate::ui::profile::PREVIEW_BG
                            && plate.rect.height() > 100.0 =>
                    {
                        Some(plate.rect)
                    }
                    _ => None,
                })
                .collect()
        };
        // The columns drawn inside it, as (x, height) — the shape itself.
        let columns =
            |shapes: &[egui::epaint::ClippedShape], picture: egui::Rect| -> Vec<(f32, f32)> {
                shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        egui::Shape::Rect(plate)
                            if plate.rect.width() < 20.0
                                && plate.rect.height() < picture.height()
                                && picture.contains(plate.rect.center()) =>
                        {
                            Some((plate.rect.min.x, plate.rect.height()))
                        }
                        _ => None,
                    })
                    .collect()
            };

        let shapes = frame(&mut screen, Vec::new());
        let pictures = big(&shapes);
        assert_eq!(pictures.len(), 1, "one big picture: {pictures:?}");
        let picture = pictures[0];
        assert!(picture.width() > 1000.0, "it spans the page: {picture:?}");
        // Above the foot, which owns the bottom strip of the page.
        assert!(
            picture.bottom() < 840.0,
            "the picture stands above the foot: {picture:?}"
        );
        // Its name and its numbers stand under it.
        let texts: Vec<String> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("Flat 20 km")
                && text.contains("20.00 km")
                && text.contains("up")),
            "the line under the picture names the route and its numbers: {texts:?}"
        );

        // A flat route: every column the same height. A ramp: a tall middle. The picture follows the marker.
        let flat = columns(&shapes, picture);
        assert!(!flat.is_empty(), "a 1 % route has columns");
        let flat_peak = flat.iter().map(|(_, h)| *h).fold(0.0_f32, f32::max);

        screen.set_cursor(Kind::Virtual, 7);
        let shapes = frame(&mut screen, Vec::new());
        let pictures = big(&shapes);
        assert_eq!(pictures.len(), 1, "still one picture");
        let ramp = columns(&shapes, pictures[0]);
        assert!(!ramp.is_empty(), "the ramp has columns");
        let ramp_peak = ramp.iter().map(|(_, h)| *h).fold(0.0_f32, f32::max);
        assert!(
            ramp_peak > flat_peak + 20.0,
            "the ramp's climb is drawn taller than the flat route's: {ramp_peak:.1} vs {flat_peak:.1}"
        );
        let texts: Vec<String> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("Ramp 10 km")),
            "and the line under it followed: {texts:?}"
        );
    }

    /// The strip under the list carries the same kilometre lines the editor's picture does: a shape without a
    /// scale is a shape a rider cannot measure a stretch on.
    #[test]
    fn the_strip_marks_every_kilometre() {
        let (config, config_path, _library, _shelf) = scratch("picker-kilometres");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);
        // The 20 km route: nineteen lines, and the plate's own edge is the twentieth.
        let row = screen
            .profiles
            .iter()
            .position(|route| route.name == "Flat 20 km")
            .expect("the flat 20 km route");
        screen.set_cursor(Kind::Virtual, row);

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        let picture = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(plate)
                    if plate.fill == crate::ui::profile::PREVIEW_BG
                        && plate.rect.height() > 100.0 =>
                {
                    Some(plate.rect)
                }
                _ => None,
            })
            .expect("the big picture");
        let mut lines: Vec<f32> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == crate::ui::profile::KILOMETRE_LINE
                        && picture.contains(points[0]) =>
                {
                    Some(points[0].x)
                }
                _ => None,
            })
            .collect();
        lines.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(lines.len(), 19, "20 km: 19 lines: {lines:?}");
        let step = picture.width() / 20.0;
        for (index, x) in lines.iter().enumerate() {
            let expected = picture.left() + (index as f32 + 1.0) * step;
            assert!(
                (x - expected).abs() < 1.0,
                "line {} stands at {x:.1}, expected {expected:.1}",
                index + 1
            );
        }
    }

    /// A picker with nothing in it draws no picture: there is no route to show.
    #[test]
    fn an_empty_picker_draws_no_big_picture() {
        let (config, config_path, _library, _shelf) = scratch("picker-strip-empty");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Real);

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();
        let plates = output
            .shapes
            .iter()
            .filter(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(plate)
                    if plate.fill == crate::ui::profile::PREVIEW_BG && plate.rect.height() > 100.0)
            })
            .count();
        assert_eq!(plates, 0, "an empty library has no shape to draw");
    }

    /// The home screen runs under the app's own style too — its slider wears the app's radius, not egui's
    /// default — and its hint lines are a tier below the body: a sentence that explains a choice must not
    /// compete with the answer it explains.
    #[test]
    fn the_home_screen_runs_under_the_app_style_and_its_hints_are_small() {
        let (config, config_path, _library, _shelf) = scratch("home-style");
        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        let mut screen = StartScreen::new(&config, &config_path, None, None);

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1080.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        // A chosen chip's plate: the amber one. Its corner is the app's radius, not egui's default 2 — the one
        // thing a page that forgot the style would show.
        let chip = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(plate)
                    if plate.fill == crate::ui::style::AMBER && plate.rect.height() > 30.0 =>
                {
                    Some(plate)
                }
                _ => None,
            })
            .expect("a chosen chip's plate");
        assert_eq!(
            chip.corner_radius,
            egui::CornerRadius::same(6),
            "the app's radius — the page runs under the app style"
        );

        // The hint line, and the route line it must not compete with.
        let height_of = |needle: &str| -> f32 {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.text().contains(needle) => {
                        Some(text.galley.size().y)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no line containing {needle}"))
        };
        let hint = height_of("surface gravel");
        let body = height_of("no route picked yet");
        assert!(
            hint < body,
            "the hint is smaller than the page's own line: {hint:.1} against {body:.1}"
        );
        assert!(
            (hint - crate::ui::style::HINT_PT * scale * 1.2).abs() < 4.0,
            "and it is the hint tier: {hint:.1} for {} pt",
            crate::ui::style::HINT_PT
        );
    }

    /// A picker is a page like the others: it runs under the app's own style. The row plate's corner is the
    /// app's radius, not egui's default — the one thing a page that forgot the style would show.
    #[test]
    fn a_picker_runs_under_the_app_style() {
        let (config, config_path, _library, _shelf) = scratch("picker-style");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);
        screen.set_cursor(Kind::Virtual, 1);

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        // The picked row's plate: the amber one, one row tall.
        let plate = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(plate)
                    if plate.fill == crate::ui::style::AMBER
                        && plate.rect.width() > 600.0
                        && (20.0..60.0).contains(&plate.rect.height()) =>
                {
                    Some(plate)
                }
                _ => None,
            })
            .expect("the picked row is plated");
        assert_eq!(
            plate.corner_radius,
            egui::CornerRadius::same(6),
            "the app's radius, not egui's default 2 — the page runs under the app style"
        );
    }

    /// The two squares at the right end of a route's row: the first opens **that** row in the editor, the
    /// second asks before its file goes. Both are pressed in the row — the foot keeps only Choose, New route
    /// and Back — and a square is not a row: pressing one does not also pick the route.
    #[test]
    fn a_route_rows_squares_edit_and_delete() {
        let (config, config_path, _library, _shelf) = scratch("route-squares");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);
        let first = screen.profiles.get(0).expect("a route").clone();
        let second = screen.profiles.get(1).expect("a second route").clone();

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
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
            output.shapes
        };
        let click = |screen: &mut StartScreen, pos: egui::Pos2| {
            for pressed in [true, false] {
                let _ = frame(
                    screen,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::default(),
                        },
                    ],
                );
            }
        };

        // The squares: a row's controls are the only square shapes in the list (the picture is wide, the
        // marker is a triangle). Grouped by row, the first row's are at the top.
        let squares = |shapes: &[egui::epaint::ClippedShape]| -> Vec<egui::Rect> {
            let mut found: Vec<egui::Rect> = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(plate)
                        if (plate.rect.width() - plate.rect.height()).abs() < 1.5
                            && (20.0..45.0).contains(&plate.rect.width()) =>
                    {
                        Some(plate.rect)
                    }
                    _ => None,
                })
                .collect();
            found.sort_by(|a, b| {
                a.min
                    .y
                    .partial_cmp(&b.min.y)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(
                        a.min
                            .x
                            .partial_cmp(&b.min.x)
                            .unwrap_or(std::cmp::Ordering::Equal),
                    )
            });
            found
        };
        let shapes = frame(&mut screen, Vec::new());
        let squares = squares(&shapes);
        assert!(
            squares.len() >= 4,
            "two squares per row, two rows drawn: {squares:?}"
        );
        let top = squares[0].min.y;
        let first_row: Vec<egui::Rect> = squares
            .iter()
            .copied()
            .filter(|square| (square.min.y - top).abs() < 1.0)
            .collect();
        assert_eq!(
            first_row.len(),
            2,
            "edit and delete in one row: {first_row:?}"
        );
        let (edit, delete) = (
            first_row[0].center(),
            first_row[first_row.len() - 1].center(),
        );
        assert!(edit.x < delete.x, "the editor's square comes first");

        // The bin: a question about **that** row, and nothing deleted yet.
        click(&mut screen, delete);
        assert!(screen.picker.is_some(), "the list stays up");
        let (dialog, ask) = screen.dialog.as_ref().expect("the bin asks");
        assert!(
            matches!(ask, Ask::DeleteRoute { path, .. } if path == &first.path),
            "the question is about the row whose square was pressed"
        );
        assert!(
            dialog.message().contains(&first.name),
            "{:?}",
            dialog.message()
        );
        assert!(first.path.exists(), "asking deletes nothing");
        screen.dialog = None;

        // The pencil: the editor, on that row's own stretches — and no ride was started by the click.
        click(&mut screen, edit);
        let editor = screen.editor.as_ref().expect("the editor opens");
        assert_eq!(editor.draft().name, first.name);
        assert_ne!(
            editor.draft().name,
            second.name,
            "the row that was pressed, not its neighbour"
        );
        screen.close_editor();
        assert!(screen.dialog.is_none(), "the click asked nothing");
    }

    /// The way back lives in the settings: the shipped routes that are missing are written again, and the
    /// answer says how many.
    #[test]
    fn the_settings_put_the_shipped_routes_back() {
        let (config, config_path, _library, _shelf) = scratch("editor-restore");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);
        let path = screen
            .profiles
            .get(0)
            .expect("a shipped route")
            .path
            .clone();
        screen.profiles.remove(&path).expect("deleting one");
        // And one of the app's own **workouts**, which the same button has to bring back.
        let workout = screen
            .profiles
            .of_kind(crate::profiles::FileKind::Workout)
            .next()
            .expect("a shipped workout")
            .path
            .clone();
        screen.profiles.remove(&workout).expect("deleting one");

        screen.restore_shipped();
        assert!(path.exists(), "the file is back");
        assert!(workout.exists(), "and so is the workout");
        let (dialog, _) = screen.dialog.as_ref().expect("news");
        assert_eq!(dialog.title(), "Files restored");
        assert!(dialog.message().contains('2'), "{:?}", dialog.message());

        // Nothing missing: the page says so instead of pretending to work.
        screen.dialog = None;
        screen.restore_shipped();
        let (dialog, _) = screen.dialog.as_ref().expect("news");
        assert_eq!(dialog.title(), "Shipped files");
        assert!(dialog.message().contains("Nothing was missing"));
    }

    /// `ctrl+z` on the editor page takes back what the page changed — the same key a rider reaches for in
    /// every other program — and a plain `z` does nothing (it is a letter, not a command).
    #[test]
    fn ctrl_z_takes_back_a_change_on_the_editor_page() {
        let (config, config_path, _library, _shelf) = scratch("editor-undo");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_editor(None);
        {
            let editor = screen.editor.as_mut().expect("the page");
            assert!(editor.set_grade(0, 6.0));
            assert_eq!(editor.draft().stretches[0].pct, 6.0);
        }

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |ctrl: bool| egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                ctrl,
                ..egui::Modifiers::default()
            },
        };
        let run = |screen: &mut StartScreen, event: egui::Event| {
            // A frame's modifiers reach the page as `InputState::modifiers`, which egui only sets from
            // `ModifiersChanged` — the key event's own copy is not what `input.modifiers` reports.
            let modifiers = match &event {
                egui::Event::Key { modifiers, .. } => *modifiers,
                _ => egui::Modifiers::default(),
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    events: vec![egui::Event::ModifiersChanged(modifiers), event],
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
        };

        // `z` alone: a letter, and the page ignores it.
        run(&mut screen, key(false));
        assert_eq!(
            screen.editor.as_ref().expect("the page").draft().stretches[0].pct,
            6.0,
            "a plain z is not a command"
        );
        run(&mut screen, key(true));
        assert_eq!(
            screen.editor.as_ref().expect("the page").draft().stretches[0].pct,
            1.0,
            "ctrl+z puts the gradient back"
        );
    }

    /// A route designed on the page is a file in the folder, and the list that offered the page shows it —
    /// the save answers with a box, and the box carries the path.
    #[test]
    fn a_route_designed_on_the_page_is_saved_and_listed() {
        let (config, config_path, _library, _shelf) = scratch("editor-save");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);
        let before = screen.picker_len(Kind::Virtual);

        screen.open_editor(None);
        assert!(screen.editor.is_some(), "the page opens on a new route");
        {
            let editor = screen.editor.as_mut().expect("the page");
            editor.draft_mut().name = "Evening 6 km".into();
            editor.draft_mut().stretches = vec![
                crate::ui::editor::DraftStretch { km: 4.0, pct: 1.0 },
                crate::ui::editor::DraftStretch { km: 2.0, pct: 5.0 },
            ];
        }
        screen.save_draft();

        assert!(screen.editor.is_none(), "saving closes the page");
        assert_eq!(
            screen.picker,
            Some(Kind::Virtual),
            "and goes back to the list it came from"
        );
        assert_eq!(screen.picker_len(Kind::Virtual), before + 1);
        // By name, not by position: the folder holds the app's own workouts as well, and the row a route of
        // the rider's lands on is the folder's business, not this test's.
        let last = screen
            .profiles
            .iter()
            .find(|route| route.name == "Evening 6 km")
            .expect("the new row");
        assert_eq!(last.name, "Evening 6 km");
        assert_eq!(
            last.session().map(|profile| profile.distance_m()),
            Some(6_000.0)
        );
        assert!(
            matches!(
                screen.dialog.as_ref().map(|(_, ask)| ask),
                Some(Ask::Nothing)
            ),
            "a save answers with a box"
        );
        // The file is where the box says: numbered after the files that come with the app — read out of the
        // folder rather than guessed at, because how many the app ships is not this test's business.
        let written = std::fs::read_dir(config.data_dir().join("virtual-routes"))
            .expect("the folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .find(|name| name.ends_with("-evening-6-km.toml"))
            .unwrap_or_else(|| panic!("no evening-6-km file was written"));
        assert!(
            last.path.ends_with(&written),
            "the row and the file are the same one"
        );
        let box_text = screen
            .dialog
            .as_ref()
            .map(|(dialog, _)| dialog.message().to_string())
            .unwrap_or_default();
        assert!(
            box_text.contains(&written),
            "the box names the file it wrote: {box_text}"
        );
    }

    /// A draft that cannot be a route yet stops at the page: the reason is a line in its foot, nothing is
    /// written, and the fields are still there.
    #[test]
    fn a_draft_without_a_name_stops_at_the_page() {
        let (config, config_path, _library, _shelf) = scratch("editor-refused");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_editor(None);
        let files = |screen: &StartScreen| {
            std::fs::read_dir(screen.profiles.dir())
                .expect("the folder")
                .count()
        };
        let before = files(&screen);
        screen.save_draft();
        assert!(screen.editor.is_some(), "the page stays open");
        assert!(screen.dialog.is_none(), "a refusal is a line, not a box");
        assert_eq!(files(&screen), before, "nothing was written");
    }

    /// The editor is the one page in the app where a keystroke throws work away, so a draft that was changed is
    /// asked about: `esc` and the *Back* button raise the same box, its way out keeps the draft, and only the
    /// button that acts leaves the page.
    #[test]
    fn leaving_a_changed_editor_asks_first() {
        let (config, config_path, _library, _shelf) = scratch("editor-discard");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_editor(None);
        screen.editor.as_mut().expect("the page").draft_mut().name = "Evening 6 km".into();

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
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
            output.shapes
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
        let click = |screen: &mut StartScreen, pos: egui::Pos2| {
            for pressed in [true, false] {
                let _ = frame(
                    screen,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::default(),
                        },
                    ],
                );
            }
        };
        let texts = |shapes: &[egui::epaint::ClippedShape]| -> Vec<String> {
            shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect()
        };

        // The key: the box, not the way out — and the page with its draft is still behind it.
        frame(&mut screen, key(egui::Key::Escape));
        assert!(screen.editor.is_some(), "the page stays open");
        let (dialog, ask) = screen.dialog.as_ref().expect("the box asks");
        assert!(matches!(ask, Ask::DiscardDraft));
        assert_eq!(dialog.title(), "Discard changes?");
        assert!(
            dialog.message().contains("Evening 6 km"),
            "the box names the route: {:?}",
            dialog.message()
        );

        // Its own words, drawn: the box that acts and the way out, in the app's own two buttons.
        let drawn = texts(&frame(&mut screen, vec![]));
        for label in ["Discard changes?", "Discard", "Keep editing"] {
            assert!(drawn.iter().any(|line| line == label), "{label:?} is drawn");
        }

        // `escape` again is the way out of the box: the page keeps the draft, and the box is gone.
        frame(&mut screen, key(egui::Key::Escape));
        assert!(screen.dialog.is_none(), "the way out answers the box");
        assert!(screen.editor.is_some(), "and stays on the page");
        assert_eq!(
            screen.editor.as_ref().expect("the page").draft().name,
            "Evening 6 km",
            "the draft is untouched"
        );

        // The *Back* button raises the same question — one decision with two ways in.
        let shapes = frame(&mut screen, vec![]);
        let back = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Back" => {
                    Some(text.pos + text.galley.size() * 0.5)
                }
                _ => None,
            })
            .expect("a Back button is drawn in the foot");
        click(&mut screen, back);
        let (dialog, ask) = screen.dialog.as_ref().expect("the button asks too");
        assert!(matches!(ask, Ask::DiscardDraft));
        assert_eq!(dialog.title(), "Discard changes?");
        assert!(screen.editor.is_some(), "and the page is still open");

        // And the button that acts is what leaves: the draft is dropped, the list is back.
        frame(&mut screen, key(egui::Key::Enter));
        assert!(screen.editor.is_none(), "discarding leaves the page");
        assert!(screen.dialog.is_none());
        assert_eq!(
            screen.picker,
            Some(Kind::Virtual),
            "and goes back to the list"
        );
    }

    /// A page that was only looked at is not worth a question — neither a fresh draft nor a route opened from
    /// the list and left alone.
    #[test]
    fn leaving_an_untouched_editor_asks_nothing() {
        let (config, config_path, _library, _shelf) = scratch("editor-looked-at");
        let ctx = crate::ui::style::headless_context();
        let escape = |screen: &mut StartScreen| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(1440.0, 900.0),
                    )),
                    events: vec![egui::Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::default(),
                    }],
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
        };

        // A fresh draft: the page opens with one stretch on it, and that is not a change.
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_editor(None);
        escape(&mut screen);
        assert!(screen.editor.is_none(), "a fresh page leaves at once");
        assert!(screen.dialog.is_none(), "and asks nothing");
        assert_eq!(screen.picker, Some(Kind::Virtual));

        // A route from the list, opened and left alone: the file's own numbers are not a change either.
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_editor(Some(1));
        assert!(screen.editor.is_some(), "the page opens on the row");
        escape(&mut screen);
        assert!(
            screen.editor.is_none(),
            "an untouched file leaves at once too"
        );
        assert!(screen.dialog.is_none(), "and asks nothing");
    }

    /// `e` on the picker opens the row the cursor stands on — and a file that cannot be read says why
    /// instead of opening an empty page.
    #[test]
    fn e_opens_the_highlighted_route_and_says_why_for_a_broken_one() {
        let (config, config_path, _library, _shelf) = scratch("editor-edit");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.open_picker(Kind::Virtual);

        // A route that reads: the page opens on its own stretches.
        screen.open_editor(Some(1));
        let editor = screen.editor.as_ref().expect("the page");
        assert_eq!(editor.draft().name, "Rolling 40 km");
        assert_eq!(editor.draft().stretches.len(), 20);
        assert!(
            editor.source().is_some(),
            "an edit writes its own file back"
        );
        screen.close_editor();

        // One that does not: the row is there, but there is nothing to edit.
        std::fs::write(
            screen.profiles.dir().join("09-half.toml"),
            "name = \"Half\n",
        )
        .expect("a broken file");
        screen.open_picker(Kind::Virtual);
        let broken = screen.picker_len(Kind::Virtual) - 1;
        screen.open_editor(Some(broken));
        assert!(screen.editor.is_none(), "nothing to edit");
        assert!(
            screen
                .status
                .as_deref()
                .unwrap_or("")
                .contains("09-half.toml"),
            "the reason names the file: {:?}",
            screen.status
        );
    }

    /// The difficulty is a **slider** on the home screen: the row is labelled, the value it stands at is
    /// drawn beside it, and the keys move the same value by the same step — one control with two ways in.
    #[test]
    fn the_home_screen_offers_the_difficulty_as_a_slider() {
        let (config, config_path, _library, _shelf) = scratch("difficulty-slider");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.difficulty = 1.25;
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |key: egui::Key| {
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
        let drawn = |output: &egui::FullOutput| -> Vec<String> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect()
        };

        let output = frame(&mut screen, vec![]);
        let texts = drawn(&output);
        assert!(
            texts.iter().any(|text| text == "DIFFICULTY"),
            "the row is labelled: {texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("1.25")),
            "the slider shows the value it stands at: {texts:?}"
        );

        // The rail and the number are **on one line**: the rail is centred in the row the value occupies.
        // They were 9 px apart, because egui drew the value in a padded plate taller than the rail's row —
        // which is exactly what "move the slider to the middle of the field" was.
        let rail = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.height() < 14.0 && rect.rect.width() > 200.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("the rail is drawn");
        let value = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().contains("1.25") => {
                    Some((text.pos.y, text.galley.size().y))
                }
                _ => None,
            })
            .expect("the value is drawn");
        let value_centre = value.0 + value.1 / 2.0;
        assert!(
            (rail.center().y - value_centre).abs() < 1.0,
            "the rail sits at {:.1} and the value at {value_centre:.1}",
            rail.center().y
        );

        // The keys move the same value — by the step the slider snaps to — and the slider redraws it.
        let _ = frame(&mut screen, key(egui::Key::Plus));
        assert!(
            (screen.difficulty - 1.30).abs() < 1e-9,
            "one `+` is one step: {}",
            screen.difficulty
        );
        let texts = drawn(&frame(&mut screen, vec![]));
        assert!(
            texts.iter().any(|text| text.contains("1.30")),
            "the slider follows the key: {texts:?}"
        );
    }

    /// A workout dropped into the folder is a row of **its own list** — its length and load under headings of
    /// their own, its own sentence as the row's hint, no thumbnail — and picking it and starting it is the
    /// workout's own action. The sessions' list stays exactly what it was: routes, with a distance and a climb.
    #[test]
    fn an_erg_file_is_a_row_of_the_workouts_list() {
        let (config, config_path, _library, _) = scratch("erg-row");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // Dropped where the app reads for sessions — the same folder the routes live in.
        let folder = screen.profiles.dir().to_path_buf();
        std::fs::write(
            folder.join("intervals.erg"),
            "[COURSE HEADER]\nDESCRIPTION = INTERVALS\nMINUTES WATTS\n[END COURSE HEADER]\n\
             [COURSE DATA]\n0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
        )
        .unwrap();
        // The picker reads the folder when it opens, as it does in the app.
        screen.open_picker(Kind::Workout);

        let (columns, rows) = screen.picker_table(Kind::Workout);
        let headings: Vec<&str> = columns.iter().map(|column| column.heading).collect();
        assert_eq!(
            headings,
            ["workout", "time", "load", "delete"],
            "the workouts' own columns - and the bin, but no pencil"
        );
        let row = rows
            .iter()
            .find(|row| row.cells.first().is_some_and(|cell| cell == "INTERVALS"))
            .expect("the workout is a row, under the name the file gives it");
        let length = Units::format_duration(240.0);
        assert_eq!(row.cells, ["INTERVALS", length.as_str(), "225 W"]);
        assert!(
            row.picture.is_empty(),
            "a load over time is not a gradient over a distance"
        );
        assert!(
            row.hint.as_deref().is_some_and(|hint| hint.contains('4')),
            "the row says what the workout is: {:?}",
            row.hint
        );

        // And the sessions' list is untouched by it: its own columns, and not one workout row.
        let (columns, rows) = screen.picker_table(Kind::Virtual);
        let headings: Vec<&str> = columns.iter().map(|column| column.heading).collect();
        assert_eq!(
            headings,
            ["session", "distance", "up", "edit", "delete"],
            "a workout is not a guest in the sessions' list"
        );
        assert!(
            !rows
                .iter()
                .any(|row| row.cells.first().is_some_and(|cell| cell == "INTERVALS")),
            "the workout is not in the sessions' list"
        );

        // Enter on the row: a workout, not a session — and starting it hands the app the workout's own
        // action. The **dropped** workout is the row this is about, and the app's own shipped workouts share
        // the list with it, so it is found by name.
        let row = (0..screen.picker_len(Kind::Workout))
            .find(|index| {
                screen
                    .folder_route(Kind::Workout, *index)
                    .is_some_and(|route| route.name == "INTERVALS")
            })
            .expect("the dropped workout is a row");
        screen.set_cursor(Kind::Workout, row);
        screen.choose(Kind::Workout);
        let Some(Choice::Workout(workout)) = screen.choice.clone() else {
            panic!("a workout was picked: {:?}", screen.choice);
        };
        assert_eq!(workout.duration_s(), 240.0);
        assert!(matches!(screen.start(), StartAction::Workout(_, _)));
    }

    /// The workouts' list is a list of a rider's **files**, so it carries the bin and nothing else: the editor
    /// draws routes, and a pencil that opened a page of nothing would be a lie about what `e` does.
    #[test]
    fn the_workout_list_offers_the_bin_and_not_the_editor() {
        let (config, config_path, _library, _) = scratch("erg-controls");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let folder = screen.profiles.dir().to_path_buf();
        std::fs::write(
            folder.join("intervals.erg"),
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
             0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
        )
        .unwrap();
        screen.open_picker(Kind::Workout);

        use crate::ui::table::RowControls;
        let controls = Kind::Workout.controls();
        assert_eq!(controls.count(), 1, "one square: the bin");
        assert!(!controls.is_edit(0), "and it is not the pencil");
        assert!(
            controls
                .tip(0, 0)
                .is_some_and(|tip| tip.starts_with("Deletes")),
            "whose tooltip says what it does"
        );
        // A session's row keeps both squares, and its pencil is the pencil.
        assert_eq!(Kind::Virtual.controls().count(), 2);
        assert!(Kind::Virtual.controls().is_edit(0));

        // And even handed the row of the workouts' list, the editor refuses a workout rather than opening over
        // it: the row is the **list's** own, and the editor makes the translation itself.
        screen.open_editor(Some(0));
        assert!(screen.editor.is_none(), "no editor over a workout");
        let said = screen.status.clone().unwrap_or_default();
        assert!(said.contains("workout"), "{said}");
    }

    /// A ride picked out of the **history** is taken over as what it was: a ride that was a workout becomes
    /// that workout again (its own prescription, so the home screen shows the prescription picture and the
    /// ride is a workout ride, exactly as if the `.erg` had been picked), a plain ride its recorded track.
    /// The one case that falls back is a workout whose files hold no prescription, and that says why.
    #[test]
    fn a_ride_from_the_history_is_taken_over_as_what_it_was() {
        let workout = crate::erg::parse(
            "[COURSE HEADER]\nDESCRIPTION = SWEET SPOT\nMINUTES WATTS\n[END COURSE HEADER]\n\
             [COURSE DATA]\n0.0 150\n10.0 150\n10.0 220\n20.0 220\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("the workout parses");
        let path = PathBuf::from("/tmp/a-ride.tcx");

        // A workout ride with its prescription: the workout, and nothing to explain.
        let (choice, note) = taken_over(
            path.clone(),
            "SWEET SPOT".into(),
            true,
            Some(workout.clone()),
        );
        match choice {
            Choice::Workout(kept) => {
                assert_eq!(kept.marks, workout.marks, "the ride's own prescription");
                assert_eq!(kept.name, "SWEET SPOT");
            }
            other => panic!("a workout ride has to be that workout again: {other:?}"),
        }
        assert_eq!(note, None, "nothing to explain");

        // The flag without the prescription: the track is ridden, and the foot says why.
        let (choice, note) = taken_over(path.clone(), "OLD INTERVALS".into(), true, None);
        assert!(
            matches!(choice, Choice::RideFile { .. }),
            "without a prescription there is only the track: {choice:?}"
        );
        let said = note.expect("a workout with no prescription says so");
        assert!(
            said.contains("OLD INTERVALS") && said.contains("workout"),
            "{said}"
        );

        // A plain ride: the track is the route, and there is nothing to say about it.
        let (choice, note) = taken_over(path.clone(), "Flat 20 km".into(), false, None);
        assert!(matches!(choice, Choice::RideFile { .. }), "{choice:?}");
        assert_eq!(note, None);
    }

    /// The **picked** line on the home screen carries the same picture the row it was picked from carries: a
    /// route its gradients, a **workout its prescription** — not the amber triangle. The triangle is left for
    /// the one thing with no picture at all.
    #[test]
    fn the_picked_line_is_pictured_like_the_row_it_came_from() {
        let (config, config_path, _library, _) = scratch("picked-picture");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let folder = screen.profiles.dir().to_path_buf();
        std::fs::write(
            folder.join("shape.erg"),
            "[COURSE HEADER]\nDESCRIPTION = INTERVALS\nMINUTES WATTS\n[END COURSE HEADER]\n\
             [COURSE DATA]\n0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
        )
        .unwrap();
        screen.open_picker(Kind::Workout);

        let row = (0..screen.picker_len(Kind::Workout))
            .find(|index| {
                screen
                    .folder_route(Kind::Workout, *index)
                    .is_some_and(|route| route.name == "INTERVALS")
            })
            .expect("the workout is a row");
        screen.set_cursor(Kind::Workout, row);
        screen.choose(Kind::Workout);
        assert!(
            matches!(screen.choice, Some(Choice::Workout(_))),
            "the workout is what is picked: {:?}",
            screen.choice
        );
        assert!(
            screen.chosen_grades().is_none(),
            "a workout has no gradients — it is the picture of its prescription that stands for it"
        );

        // Drawn: the riding line carries a **filled** picture (a mesh), not the triangle, and the workout's
        // own summary stands beside it.
        let frame = |screen: &mut StartScreen| {
            let ctx = crate::ui::style::headless_context();
            let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    let _ = screen.ui(ui);
                },
            );
            output.textures_delta.clear();
            output.shapes
        };
        let shapes = frame(&mut screen);
        let meshes: Vec<egui::Rect> = shapes
            .iter()
            .filter(|clipped| matches!(clipped.shape, egui::Shape::Mesh(_)))
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .collect();
        assert_eq!(
            meshes.len(),
            1,
            "one picture on the home screen: {meshes:?}"
        );
        let picture = meshes[0];
        assert!(
            picture.width() > picture.height(),
            "a picture plate, not a marker: {picture:?}"
        );
        let name_x = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().contains("INTERVALS") => {
                    Some(clipped.shape.visual_bounding_rect().left())
                }
                _ => None,
            })
            .next()
            .expect("the workout's name is on the line");
        assert!(
            picture.right() <= name_x,
            "the picture stands **in front of** the name ({picture:?} against {name_x})"
        );
        let texts: Vec<String> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("INTERVALS")),
            "and its name is on the line: {texts:?}"
        );

        // A picked file with no shape keeps the triangle: there is nothing to draw, and a marker says so.
        let (config, config_path, _library, _) = scratch("picked-picture-empty");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let rides = config.data_dir().join("rides");
        std::fs::create_dir_all(&rides).expect("the rides folder");
        std::fs::write(rides.join("nothing.tcx"), "not a route")
            .expect("a file that is not a route");
        screen.choice = Some(Choice::RideFile {
            path: rides.join("nothing.tcx"),
            name: "nothing".to_string(),
        });
        assert!(
            screen.chosen_grades().is_none(),
            "nothing to draw in a gradient picture"
        );
        let shapes = frame(&mut screen);
        let triangles = shapes
            .iter()
            .filter(|clipped| matches!(clipped.shape, egui::Shape::Path(_)))
            .count();
        assert!(
            shapes
                .iter()
                .all(|clipped| !matches!(clipped.shape, egui::Shape::Mesh(_))),
            "no picture, no filled shape: {triangles} path(s), the triangle among them"
        );
    }

    /// A workout row carries its own **picture** — the table is handed the prescription, not a series of
    /// gradients — and the page above the foot draws the same thing at page width, with the workout's own line
    /// under it. The two lists answer differently, which is the point: one list, one kind of picture.
    #[test]
    fn a_workout_row_and_the_page_above_its_foot_are_pictured() {
        use crate::ui::table::{Rows, Thumb};
        let (config, config_path, _library, _) = scratch("workout-thumb");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        let folder = screen.profiles.dir().to_path_buf();
        std::fs::write(
            folder.join("intervals.erg"),
            "[COURSE HEADER]\nDESCRIPTION = INTERVALS\nMINUTES WATTS\n[END COURSE HEADER]\n\
             [COURSE DATA]\n0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
        )
        .unwrap();
        screen.open_picker(Kind::Workout);

        let (_, rows) = screen.picker_table(Kind::Workout);
        let row = rows
            .iter()
            .position(|row| row.cells.first().is_some_and(|cell| cell == "INTERVALS"))
            .expect("the workout is a row");
        assert!(
            matches!(rows.thumb(row), Thumb::Workout(_)),
            "a workout's row is pictured by its prescription"
        );
        assert!(
            rows[row].picture.is_empty(),
            "and not by a series of gradients"
        );

        // A session's row is the other answer, on the same table.
        let (_, sessions) = screen.picker_table(Kind::Virtual);
        assert!(
            matches!(sessions.thumb(0), Thumb::Grades(_)),
            "a session is still pictured by its gradient shape"
        );

        // The page above the foot: the prescription, and the workout's own line under it.
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();
        // The page's picture is the **wide, tall** one; a row's own thumbnail is a few dozen pixels across.
        // Both are meshes, so the test has to tell them apart by size — that is what "big above the foot"
        // means, and it is what an assertion on "a mesh exists" would have missed.
        let meshes: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter(|clipped| matches!(clipped.shape, egui::Shape::Mesh(_)))
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .collect();
        assert!(
            meshes
                .iter()
                .any(|rect| rect.width() > 400.0 && rect.height() > 60.0),
            "the prescription is drawn big above the foot: {meshes:?}"
        );
        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts.iter().any(|text| text.contains("at an average of")),
            "the workout's own line stands under it: {texts:?}"
        );
    }

    /// A **workout** picked on the home screen: the graph is the view it is drawn in whatever was chosen
    /// before, the surface and the difficulty are switched off (and say why), and their keys are refused —
    /// while the rider's *stored* view choice stays untouched for the next route.
    #[test]
    fn a_workout_switches_the_road_rows_off() {
        let (config, config_path, _library, _shelf) = scratch("workout-home");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // The rider's own choice before the workout: the map. It has to survive all of this.
        screen.view = View::Map;
        let workout = crate::erg::parse(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
             0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("the workout parses");
        screen.take_route(Choice::Workout(workout));

        assert!(screen.is_workout());
        assert!(!screen.has_place());
        assert_eq!(
            screen.view(),
            View::Graph,
            "a workout is drawn as the graph, not on the map"
        );
        assert_eq!(screen.view, View::Map, "and the rider's own choice is kept");
        // The two lines under those rows: what the ride is drawn as, and that the surface is not sent.
        assert!(
            screen.view_line().starts_with("Graph"),
            "{}",
            screen.view_line()
        );
        assert!(
            screen.choice_line().starts_with("surface - not sent"),
            "{}",
            screen.choice_line()
        );

        // The keys of both rows are refused — with the reason in the status line, not silence.
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let key = |key: egui::Key| {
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
        let kind = screen.kind;
        let difficulty = screen.difficulty;
        for pressed in [
            key(egui::Key::Num1),
            key(egui::Key::Num3),
            key(egui::Key::Plus),
            key(egui::Key::Minus),
        ] {
            let _ = frame(&mut screen, pressed);
            assert_eq!(screen.kind, kind, "the surface key did something");
            assert!(
                (screen.difficulty - difficulty).abs() < 1e-9,
                "the difficulty key did something"
            );
            let said = screen.status.clone().unwrap_or_default();
            assert!(said.contains("power, not a slope"), "{said}");
        }

        // And the difficulty row is drawn disabled: the row's own rail is painted in the disabled ink.
        let output = frame(&mut screen, vec![]);
        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();
        assert!(
            texts
                .iter()
                .any(|text| text.contains("not sent on a workout")),
            "the surface row says why it is off: {texts:?}"
        );
    }

    /// Setting the difficulty or the surface "by hand" is written back to the config — and nothing is
    /// written when the rider left the screen's defaults alone.
    #[test]
    fn a_difficulty_set_by_hand_is_saved_and_left_alone_when_it_is_not() {
        let (config, config_path, library, _) = scratch("save-feel");
        std::fs::write(library.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // Picked the way the screen is used: `r` opens the rider's routes, `enter` takes the one that is
        // there.
        screen.open_picker(Kind::Real);
        screen.choose(Kind::Real);
        assert_eq!(
            screen.choice,
            Some(Choice::Library(0)),
            "the file is picked"
        );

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

    /// The line under the surface chips says what the *surface* costs. The difficulty is **not** in it any
    /// more: the slider right below shows it, and a value written in two places is one too many — its own
    /// test is the next one.
    #[test]
    fn the_choice_line_says_what_the_surface_costs() {
        let (config, config_path, _, _) = scratch("line");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        screen.kind = SurfaceKind::Mtb;
        let line = screen.choice_line();
        assert!(line.contains("surface mtb"), "{line}");
        assert!(line.contains("crr 0.020"), "{line}");
        assert!(line.contains("+2.0 %"), "{line}");
        assert!(
            !line.contains("difficulty"),
            "the slider is where the difficulty is read: {line}"
        );
    }

    /// Both choice rows carry their pictograms, each in the ink of **its own chip**: the chosen chip's
    /// drawing in the selection ink, the others in the resting ink — and the chip that cannot be pressed
    /// (the map, until a route with a place is picked) faded along with its chip.
    #[test]
    fn the_surface_and_view_rows_carry_their_icons() {
        let (config, path, _library, _shelf) = scratch("chip-icons");
        // The app's own window (1920 × 1080): under the app style the home screen is taller than 900 px, and a
        // row that is scrolled out of the clip is not a row that is missing.
        let screen_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1920.0, 1080.0));
        let ctx = crate::ui::style::headless_context();
        let mut screen = StartScreen::new(&config, &path, None, None);
        // The plate tone is read from the `Ui` the page is drawn in — the same place a chosen switch
        // takes it from.
        let mut chosen = Color32::TRANSPARENT;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen_rect),
                ..Default::default()
            },
            |ui| {
                chosen = crate::ui::style::AMBER;
                let _ = screen.ui(ui);
            },
        );
        output.textures_delta.clear();

        let texts: Vec<String> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect();

        // Every choice is **named** — the key it answers to is in its tooltip, never in the label.
        for name in [
            "street", "gravel", "mtb", "Map", "Distance", "Arcade", "Glider", "Graph",
        ] {
            assert!(
                texts.iter().any(|text| text == name),
                "{name} is not drawn: {texts:?}"
            );
        }
        assert!(
            !texts.iter().any(|text| text.contains("1 street")),
            "and carry no key of their own: {texts:?}"
        );

        // …and each carries its **mark**, as a character of the icon face: the seven the two rows are
        // built from stand where the seven drawings stood. A glyph, not a painting — so it arrives as
        // text, and this is the assertion that the drawn set is really gone.
        for mark in SurfaceKind::ALL
            .iter()
            .map(|kind| crate::ui::icons::surface(*kind))
            .chain(View::ALL.into_iter().map(crate::ui::icons::view))
        {
            assert!(
                texts.iter().any(|text| text == mark.codepoint),
                "the glyph {} is not drawn: {texts:?}",
                mark.codepoint
            );
        }

        // The chosen surface and the chosen view wear the selection plate — two of them, one per row.
        let plates = output
            .shapes
            .iter()
            .filter(|clipped| {
                matches!(&clipped.shape,
                    egui::Shape::Rect(rect) if rect.fill == chosen)
            })
            .count();
        assert!(
            plates >= 2,
            "the two chosen choices have to be plated like a chosen switch: {plates} plates"
        );
    }

    /// A route file dropped into the folder is a row of the virtual-route list, beside the shipped ones,
    /// and picking it hands it over like any other route. The list **is** the folder, read where it is
    /// drawn — that is the reason the folder replaced one file read at start-up.
    #[test]
    fn a_file_dropped_into_the_folder_is_a_row_of_the_picker() {
        let (config, config_path, _library, _shelf) = scratch("dropped-route");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        // The first start wrote the shipped routes; the rider now puts one of their own beside them.
        std::fs::write(
            screen.profiles.dir().join("09-evening-12-km.toml"),
            "name = \"Evening 12 km\"\n\
             stretches = [{ km = 3.0, pct = 1.0 }, { km = 1.0, pct = 3.0 }]\n",
        )
        .expect("a route file of the rider's own");

        screen.open_picker(Kind::Virtual);
        assert_eq!(
            screen.picker_len(Kind::Virtual),
            crate::profiles::shipped().len() + 1,
            "opening the list reads the folder: the dropped file is a row"
        );

        let (_columns, rows) = screen.picker_table(Kind::Virtual);
        let last = rows
            .last()
            .expect("a row for the route that was dropped in");
        assert_eq!(last.cells[0], "Evening 12 km");
        assert_eq!(last.cells[1], "4.00 km");
        assert_eq!(last.cells[2], "60 m");
        assert!(last.fault.is_none(), "a route that reads is not a fault");

        // Picking it hands the route over — a copy of it, so that the file can change afterwards.
        screen.profile_cursor = screen.picker_len(Kind::Virtual) - 1;
        screen.choose(Kind::Virtual);
        match &screen.choice {
            Some(Choice::Profile(profile)) => {
                assert_eq!(profile.name, "Evening 12 km");
                assert_eq!(profile.stretches.len(), 2);
                assert_eq!(profile.distance_m(), 4_000.0);
            }
            other => panic!("expected the dropped route, got {other:?}"),
        }
    }

    /// A route file that cannot be read is **a row that says why**, and picking it says it again instead of
    /// doing nothing. The shipped routes are unaffected, and the foot of the screen stays quiet: the file's
    /// own row is where its fault belongs.
    #[test]
    fn a_broken_route_file_is_a_row_that_says_why() {
        let (config, config_path, _library, _shelf) = scratch("broken-route");
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        std::fs::write(
            screen.profiles.dir().join("09-half-a.toml"),
            "name = \"Half a\n",
        )
        .expect("a broken file");

        screen.open_picker(Kind::Virtual);
        assert_eq!(
            screen.picker_len(Kind::Virtual),
            crate::profiles::shipped().len() + 1,
            "a broken file is a row, not a silence"
        );

        let (_columns, rows) = screen.picker_table(Kind::Virtual);
        let last = rows.last().expect("the row of the broken file");
        assert_eq!(last.cells[0], "half a", "the file's own name suggests it");
        assert_eq!(last.cells[1], "unreadable");
        assert!(
            last.fault
                .as_deref()
                .unwrap_or("")
                .contains("09-half-a.toml"),
            "the row names the file: {:?}",
            last.fault
        );

        screen.profile_cursor = screen.picker_len(Kind::Virtual) - 1;
        screen.choose(Kind::Virtual);
        assert!(
            screen.choice.is_none(),
            "a file that cannot be read is not a route"
        );
        assert!(
            screen
                .status
                .as_deref()
                .unwrap_or("")
                .contains("09-half-a.toml"),
            "picking it says why: {:?}",
            screen.status
        );
        assert!(
            screen.profiles.problems().is_empty(),
            "the folder is fine; the file is not: {:?}",
            screen.profiles.problems()
        );
    }
}
