//! The ride list: the archive as a **table** — in the place of the map while a ride is running, and in
//! the place of the route list when a rider goes looking for a route they have already ridden.
//!
//! One table rather than two, because both readers want the same things from it: when they rode, where,
//! how far, how hard, and how it stands against the best ride on that route. A second copy of nine
//! columns would be a second copy to keep in step.
//!
//! A row can be **picked** where picking means something ([`HistoryScreen::show`]'s `pickable`). On the
//! start screen that is what the list is for: it is the only place a rider finds a route they have
//! ridden, so `enter` (or a double click) rides that route again. Inside a ride the rows are read and
//! not picked — `enter` there would end the ride the rider is on — but the mouse still says which row
//! it is over, because a table with no answer to the pointer is a table you cannot read with a mouse.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use egui::{Color32, FontId, Ui};

use crate::compare::{self, RouteReference};
use crate::config::Config;
use crate::history::{History, RideEntry};
use crate::training::TrainingProfile;
use crate::ui::style::{ROW_PT, TITLE_PT};
use crate::ui::table::{self, Column, Thumb};
use crate::units::Units;

/// What the rider asked the list for.
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryAction {
    None,
    /// Leave the list.
    Close,
    /// The route of one of the rides in it — picked, not started: the page that owns the ride decides
    /// what happens with it, and on the start screen that means "this is the route you are about to
    /// ride", exactly like a row picked on a picker.
    Pick(Picked),
    /// Delete one ride out of the archive.
    ///
    /// The list does not delete anything itself, for the same reason it does not ride anything: the files
    /// belong to the page that owns the list ([`crate::history::delete_ride`]), and **a delete is a
    /// question before it is an action** — asked in a box, and a box has to take its keys out of the frame
    /// before the list is drawn, which is not something a list can do for itself. So the row only *asks*,
    /// and the answer travels back with what the question has to name: the ride's sidecar (the file the
    /// list is built from) and the words the row itself shows (`2026-10-24 10:49 · Falkenstein - 14.7 km`),
    /// so the box names the ride the rider has his eye on.
    Delete {
        sidecar: PathBuf,
        what: String,
    },
    /// Draw one ride's picture and show it where it landed.
    ///
    /// The row's own control asks for it, and — unlike the delete and the upload — it is **not a question**:
    /// nothing is changed and nothing leaves the machine, so asking would be a box for a file being written
    /// into the rider's own export folder. The list still does not write it itself: the file belongs to the
    /// ride's own files and the config's folders, which is the page's, so the ask travels on with the sidecar
    /// it is drawn from and the words the row shows.
    ///
    /// **The activity goes along where the ride has one.** A ride Strava already knows carries the id it
    /// answered the upload with, and that id is the address of the page the picture belongs on — so the page
    /// that owns the picture can open it as well as the file manager. Empty for a ride Strava has not seen:
    /// there is no page to open yet, and inventing one would send the rider to somebody else's activity.
    Picture {
        sidecar: PathBuf,
        what: String,
        activity: Option<u64>,
    },
    /// Hand one ride to Strava — **without the API**, for the rider to finish himself.
    ///
    /// The row's own control asks for it, and like the picture it is **not a question**: the app changes
    /// nothing and sends nothing, it shows the ride's file in the file manager and opens Strava's upload page
    /// (see [`crate::strava::UPLOAD_PAGE`]) so the rider picks the file there. That is the way for somebody
    /// without an API application. No request is made, so nothing says the ride arrived — what the ask carries
    /// is the ride's own file to show and its sidecar to note *that the hand-over happened*: the row then stops
    /// offering it and the API upload can say beforehand that the file was already taken to that page. The note
    /// is about the app's own act, never about Strava.
    HandOver {
        sidecar: PathBuf,
        tcx: PathBuf,
        what: String,
    },
    /// Hand one ride to Strava.
    ///
    /// Asked for by the row's own control, and a question before it is an action like the delete: the box
    /// is the page's (a box has to take its keys out of the frame before the list is drawn), so the row
    /// only asks and the answer travels on with what the question needs — the ride's sidecar (which is
    /// marked once Strava has it), the ride's own file (which is what is uploaded), and what to call the
    /// activity and the question.
    Upload {
        sidecar: PathBuf,
        tcx: PathBuf,
        name: String,
        what: String,
        /// When the file was handed to Strava's upload page by hand, where it was — so the question can name
        /// it and the rider does not upload a second copy without knowing.
        handed_over: Option<f64>,
    },
}

/// What one row of the list says about Strava — the state its control wears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowStrava {
    /// Not on Strava: the control is the button that offers it.
    Open,
    /// Being handed over right now: the control says so and offers nothing.
    Uploading,
    /// On Strava; the activity Strava named, where it named one.
    Uploaded(Option<u64>),
    /// The ride's file was taken to Strava's upload page **by hand**, and nothing came back.
    ///
    /// The app knows what it did — showed the file and opened the page — and nothing about Strava: no request
    /// was made, so no answer says the ride arrived. It is therefore **not** a tick: the hand-over square goes
    /// quiet (nothing left to hand over) and the API square stays pressable, because a rider who never
    /// finished in the browser may still upload it properly. The upload's question names the hand-over first.
    HandedOver,
    /// The ride was **driven by the app, not ridden** ([`crate::record::RideMeta::simulated`]): a headless
    /// `--simulate`, or a window ride with no hardware at all (`--no-ble`, `--speed`).
    ///
    /// It stays in the list — it is a real ride in every other sense, with a file, a distance and a place in
    /// the standing — but the way to Strava is **shut, not merely closed**: nothing on it was ridden (the
    /// speed is a flag, the power a constant), and an activity made from it would be a lie told under the
    /// rider's own name. So the square wears a lock instead of the cloud (or the file), it is not pressable,
    /// and the list offers no upload for it at all — the same square's own tooltip says why, rather than
    /// leaving a rider to wonder what a grey cloud means today.
    Simulated,
}

/// A route a ride was on, as something that can be picked up again.
///
/// Two cases, and neither can go missing: a ride on a built-in session is that session (recognised in the
/// sidecar by the route id its shape produces), and a ride on a file is taken from the **ride's own
/// TCX** — which is the route that was ridden, exactly, and is right there next to the sidecar, rather
/// than a path to a file the rider may have moved since.
#[derive(Debug, Clone, PartialEq)]
pub enum Picked {
    /// The ride's own track, and the name the ride gave the route — carried along so that the page which
    /// takes it over (the home screen, which then names it) has something to call it.
    ///
    /// A ride that was a **workout** carries two more things, and both come out of the ride's own files: the
    /// prescription it was ridden to, when the app kept one — with it, picking the row again is picking that
    /// *workout* again, the same thing the workouts' list does — and the flag that says it was a workout at
    /// all, which is what the screen needs to explain itself when the prescription is not there.
    File {
        path: PathBuf,
        name: String,
        workout: bool,
        prescription: Option<crate::erg::ErgWorkout>,
    },
    /// A training session, by value: the book it comes from can be rewritten while the list is up, and a
    /// route picked before that must not change under the rider's feet.
    Profile(TrainingProfile),
}

/// One ride as the table draws it: the cells, already formatted, and the picture of the ride.
///
/// The cells are in the order of [`COLUMNS`] and are formatted when the list is loaded, not once a frame,
/// so that a list of a thousand rides costs what it costs once.
struct Row {
    cells: [String; COLUMNS.len()],
    /// The colour the standing is written in — the ride's own standing against the best of its route, so
    /// `best` is gold and a gap is green or orange.
    gap_colour: Option<Color32>,
    /// Whether this ride was a **workout** (an `.erg` prescription rather than a road), as the sidecar says.
    ///
    /// The **flag**, and not [`Self::prescription`]: a ride recorded before the app kept the prescription is
    /// still a workout, and the row says so in its tip ([`Rows::hint`]) — it simply has no picture to draw.
    /// No colour of its own: the amber was tried on the name and taken back out, because the picked row is the
    /// amber plate and an amber name on it is invisible.
    workout: bool,
    /// The route's gradients over its distance, one per column of the picture — empty where there is no
    /// shape to draw: a file that has gone, or one that cannot be read back. A workout has none, and is
    /// pictured by [`Self::prescription`] instead.
    picture: Vec<f64>,
    /// The workout this ride was ridden to, as the ride's own sidecar kept it — the prescription *this* ride
    /// was ridden against, which is not necessarily what the `.erg` in the routes folder says today (it may
    /// have been edited, or deleted). Empty for a route ride, and empty for a workout recorded before the
    /// sidecar kept one: those rows are workouts with no picture to draw.
    prescription: Option<crate::erg::ErgWorkout>,
    /// What this row hands over if it is picked: the route, not the ride.
    picked: Picked,
    /// The ride's own record file, which is what a question about *this* row is about
    /// ([`HistoryAction::Delete`]). Kept on the row rather than looked up again, because the row is what
    /// the rider is pointing at.
    sidecar: PathBuf,
    /// The finished ride, exactly the file the recorder wrote: what an upload hands over
    /// ([`HistoryAction::Upload`]).
    tcx: PathBuf,
    /// What the activity would be called.
    name: String,
    /// Whether this ride is on Strava, as the sidecar says.
    strava: Option<crate::record::StravaUpload>,
    /// Whether this ride's file was taken to Strava's upload page **by hand** — as the sidecar says, and
    /// nothing more: no request was made, so this is not a claim that Strava has the ride.
    handed_over: Option<crate::record::HandOver>,
    /// Whether the **app drove** this ride rather than a rider riding it — as the sidecar says. Nothing here
    /// decides what happens with it: the one place is [`RowStrava`], which every square reads its state from.
    simulated: bool,
    /// Whether an upload of this ride is running **right now** — the one state that is not in the file,
    /// because it is not a fact about the ride yet.
    uploading: bool,
}

impl Row {
    /// The row in words, for a question that has to name it: when, where, how far — the three cells a
    /// rider reads a ride by, in the order they are drawn. Read off the row's own cells, so a question can
    /// never name a ride with other words than the line the rider picked.
    fn describe(&self) -> String {
        format!("{} · {} · {}", self.cells[0], self.cells[1], self.cells[2])
    }
}

/// The table's columns, in the order they are drawn — declared in the shared table's own vocabulary: when and
/// where are read as words, the numbers are right-aligned so a column can be compared down its length, and
/// the route is the one column that gives way (a name can be cut short, a number cannot).
const COLUMNS: [Column; 9] = [
    table::text("when"),
    table::name("route"),
    table::number("distance"),
    table::number("time"),
    table::number("avg W"),
    table::number("max W"),
    table::number("bpm"),
    table::number("up"),
    table::number("gap"),
];

/// The **actions a row carries**, each in a column of its own at the right end of the table: the heading says
/// what the square below it does, and the square is one pictogram with its meaning in a tooltip — a word
/// beside it made the row's own button heavier than the row.
///
/// The order is the order they are offered in: the two ways to Strava first (the API's cloud, then the file
/// the rider takes himself), then the picture, then the bin.
const UPLOAD_COLUMN: Column = table::action("upload");
/// The square that hands the ride over **without the API** — its heading is the word a rider needs to tell the
/// two Strava squares apart.
const HAND_COLUMN: Column = table::action("manual");
const PICTURE_COLUMN: Column = table::action("picture");
const DELETE_COLUMN: Column = table::action("delete");

/// The column the standing is written in — the one cell that carries a colour of its own.
const GAP_COLUMN: usize = 8;

/// The column a ride's name is written in.
///
/// Only the **tests** name it: the row colours the standing and nothing else (an amber name on a picked row
/// was yellow on yellow — see the note on `hint`), and a test that looks for a name in `cells[1]` says what it
/// means by that.
#[cfg(test)]
const ROUTE_COLUMN: usize = 1;
/// The colours the standing is written in: the app's amber for the best ride on that route, green for one
/// that beat it, orange for one that did not.
const BEST_COLOUR: Color32 = crate::ui::style::AMBER;
const AHEAD_COLOUR: Color32 = Color32::from_rgb(120, 230, 140);
const BEHIND_COLOUR: Color32 = Color32::from_rgb(235, 140, 70);
/// The ride list's own state: what it read, what it drew with last time, and which row is picked.
pub struct HistoryScreen {
    /// The archive as it was read: newest first, and what could not be read.
    rides: Vec<RideEntry>,
    unreadable: Vec<String>,
    /// Why the ride directory could not be read at all, where it could not.
    failed: Option<String>,
    /// The rows, formatted when the list was loaded.
    rows: Vec<Row>,
    /// The measured widths of the table's fixed columns — the shared table keeps them across frames and the
    /// list only has to forget them when it re-reads the archive.
    widths: table::Widths,
    /// The training sessions — the built-in ones and the rider's own — by the route id their shape
    /// produces: how a ride is recognised as having been ridden on one of them.
    profile_ids: Vec<(String, TrainingProfile)>,
    /// The picture of a ride on a **file**, keyed by its TCX. A sidecar carries the ride's distance and
    /// its climb but not the shape of it, so the file is read back — once per ride, ever, and only the
    /// first time a list shows it.
    pictures: HashMap<PathBuf, Vec<f64>>,
    /// The best complete ride of every route, for the standing column.
    bests: HashMap<String, RouteReference>,
    /// Which row the rider has picked: what `enter` acts on, and what the selected plate marks.
    selected: usize,
    /// The sidecars whose upload is running right now.
    ///
    /// Not in the sidecar and not in the row: a ride is on Strava or it is not (that is the file's
    /// business), while "the request is out" is a fact about this minute and belongs to the screen that
    /// asked for it. It is what makes the control say *Uploading* and refuse a second press.
    inflight: std::collections::HashSet<PathBuf>,
    /// What this page has to say about the last thing that was done to the archive — the deletion its
    /// owner carried out for it ([`HistoryScreen::say`]).
    ///
    /// It answers an action rather than describing a state, so it does not survive the list being read:
    /// [`HistoryScreen::load`] clears it, and the owner says the new line after the read.
    status: Option<String>,
    /// How tall the foot of the page was last time it was drawn.
    ///
    /// egui lays a panel out from the height it had **last frame**, so the frame in which the foot grows
    /// draws it at the wrong place — the first frame of a list, and any frame in which a message appears
    /// under it. The list asks for the frame that settles it rather than trusting that something else
    /// will: "der gelbe Button ist nicht ganz sichtbar" is what a foot that hangs out of the window
    /// looks like.
    foot_height: f32,
}

impl Default for HistoryScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryScreen {
    pub fn new() -> Self {
        Self {
            rides: Vec::new(),
            unreadable: Vec::new(),
            failed: None,
            rows: Vec::new(),
            widths: table::Widths::default(),
            profile_ids: Vec::new(),
            pictures: HashMap::new(),
            bests: HashMap::new(),
            selected: 0,
            inflight: std::collections::HashSet::new(),
            status: None,
            foot_height: 0.0,
        }
    }

    /// How many rides the archive had when it was read.
    pub fn rides(&self) -> usize {
        self.rides.len()
    }

    /// How many sidecars could not be read.
    pub fn unreadable(&self) -> usize {
        self.unreadable.len()
    }

    /// Why the ride directory could not be read at all, where it could not.
    pub fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Read the archive: every sidecar in `dir`, newest first, and the shape of every ride. A directory
    /// scan, which is why it happens when the list is opened and not once a frame.
    ///
    /// Nothing is forgotten between openings except the rides themselves: the pictures of rides on files
    /// are kept, so a directory costs what it costs the first time and nothing afterwards.
    pub fn load(&mut self, config: &Config, dir: &Path, profiles: &crate::profiles::Profiles) {
        // What a ride can be ridden again as, read with the list: a session is recognised by the route id
        // its shape produces, and the book is where both kinds of session are (`Profiles`).
        self.profile_ids = profiles.by_route_id(&config.profile);
        self.read(config, dir);
    }

    /// Read the archive itself — the sidecars, the rows and their pictures — with the book as it was
    /// read. Separate from [`Self::load`] because a row being deleted changes the archive and not the
    /// sessions a ride is recognised by.
    fn read(&mut self, config: &Config, dir: &Path) {
        // The directory is not kept: it used to be said at the foot of the list, and that line is gone — a
        // field nobody reads is a second answer to a question the page no longer asks.
        self.selected = 0;
        self.widths.clear();
        self.foot_height = 0.0;
        self.failed = None;
        self.unreadable.clear();
        // What the page had to say was about the archive as it *was*; the read is the newer truth.
        self.status = None;
        self.rows.clear();
        self.bests.clear();

        let history: History = match crate::history::list_rides(dir) {
            Ok(history) => history,
            Err(err) => {
                self.failed = Some(format!("{err:#}"));
                self.rides.clear();
                return;
            }
        };
        self.unreadable = history.unreadable.clone();
        self.bests = compare::fastest_per_route(&history.rides);

        // Taken out while the pictures are worked out, because that needs the cache these rows are built
        // from — and put back before anything can look at them again.
        self.rides = history.rides;
        let rides = std::mem::take(&mut self.rides);
        let units = Units::from_name(&config.ui.units);
        let offset = crate::history::local_offset();
        let mut rows = Vec::with_capacity(rides.len());
        for ride in &rides {
            let meta = &ride.meta;
            let summary = &meta.summary;

            // Against the best of the same route: the best ride says so, a complete ride gets its gap,
            // and a ride that stopped early gets nothing - a shorter ride is not a faster one.
            let mut gap = String::new();
            let mut gap_colour = None;
            if let Some(reference) = self.bests.get(&meta.route_id) {
                match compare::standing(ride, reference) {
                    Some(compare::Standing::Best) => {
                        gap = "best".to_string();
                        gap_colour = Some(BEST_COLOUR);
                    }
                    Some(compare::Standing::Gap(delta)) => {
                        gap = Units::format_delta(delta);
                        gap_colour = Some(if delta <= 0.0 {
                            AHEAD_COLOUR
                        } else {
                            BEHIND_COLOUR
                        });
                    }
                    None => {}
                }
            }

            let name = meta
                .route_name
                .clone()
                .unwrap_or_else(|| "(unnamed route)".to_string());
            let picture = self.picture_of(ride, config);
            rows.push(Row {
                cells: [
                    crate::history::format_started(meta.started_at_unix, offset),
                    name.clone(),
                    units.format_distance(meta.distance_m),
                    Units::format_duration(meta.duration_s),
                    summary
                        .avg_power_w
                        .map(|watts| format!("{watts:.0}"))
                        .unwrap_or_default(),
                    summary
                        .max_power_w
                        .map(|watts| format!("{watts}"))
                        .unwrap_or_default(),
                    summary
                        .avg_heart_rate_bpm
                        .map(|beats| format!("{beats:.0}"))
                        .unwrap_or_default(),
                    if summary.ascent_m > 0.5 {
                        units.format_elevation(summary.ascent_m)
                    } else {
                        String::new()
                    },
                    gap,
                ],
                gap_colour,
                workout: meta.workout,
                picture,
                prescription: meta.prescription.clone(),
                picked: self.picked_from(ride, name.clone()),
                sidecar: ride.sidecar.clone(),
                tcx: ride.tcx.clone(),
                name,
                strava: ride.meta.strava.clone(),
                handed_over: ride.meta.handed_over.clone(),
                simulated: ride.meta.simulated,
                uploading: self.inflight.contains(&ride.sidecar),
            });
        }
        self.rows = rows;
        self.rides = rides;
    }

    /// Say something in this page's foot: what its owner did to the archive on its behalf.
    pub fn say(&mut self, text: String) {
        self.status = Some(text);
    }

    /// Read the archive again, and leave the rider where he was.
    ///
    /// Deleting a row changes the archive, and the sidecars **are** the index ([`crate::history`]), so the
    /// list is read again rather than one row dropped — anything else would be a list of the disk as it
    /// was. What it keeps is the rider's place: a delete that threw him back to the first row would make
    /// "that one too" a hunt through the list every time. Clamped, because the row he was on may have been
    /// the last one.
    pub fn reload(&mut self, config: &Config, dir: &Path) {
        let selected = self.selected;
        self.read(config, dir);
        self.selected = selected.min(self.rows.len().saturating_sub(1));
    }

    /// The question about the selected row, as an action for the page that owns the list.
    ///
    /// The **row** is what carries the answer, so the question cannot be about a different ride than the
    /// one under the marker: its sidecar names the files, and its own words name it in the box.
    fn delete_action(&self) -> HistoryAction {
        let row = &self.rows[self.selected];
        HistoryAction::Delete {
            sidecar: row.sidecar.clone(),
            what: row.describe(),
        }
    }

    /// The upload question about the selected row, as an action for the page that owns the list.
    ///
    /// Only a ride that is **not** on Strava and **not** already on its way gets one: the control of such a
    /// row is not a button, and a key that acted anyway would upload what the list says is uploaded. A ride
    /// that was **handed over by hand** still gets one — the app cannot know whether the rider finished in the
    /// browser, so the upload stays possible and its question names the hand-over first.
    /// The picture of the ride the marker is on: what to draw it from, and the words the row shows.
    ///
    /// The activity it is already on travels with it where the row knows one, because that is what turns the
    /// gesture into the whole way: the file appears selected in the file manager **and** the page it is
    /// dragged onto is open in the browser.
    fn picture_action(&self) -> Option<HistoryAction> {
        let row = self.rows.get(self.selected)?;
        Some(HistoryAction::Picture {
            sidecar: row.sidecar.clone(),
            what: row.describe(),
            activity: row.strava.as_ref().and_then(|upload| upload.activity_id),
        })
    }

    /// The **manual** hand-over of the ride the marker is on: the file to show the rider, and the words the row
    /// shows.
    ///
    /// Offered on the same terms as the API upload — a ride Strava already has is not handed over a second time
    /// — because the two squares ask the same question ("has this ride still to go up?") in two ways, and a
    /// square that acted anyway would contradict the tick beside it.
    fn hand_over_action(&self) -> Option<HistoryAction> {
        let row = self.rows.get(self.selected)?;
        if self.state_of(row) != RowStrava::Open {
            return None;
        }
        Some(HistoryAction::HandOver {
            sidecar: row.sidecar.clone(),
            tcx: row.tcx.clone(),
            what: row.describe(),
        })
    }

    fn upload_action(&self) -> Option<HistoryAction> {
        let row = self.rows.get(self.selected)?;
        let state = self.state_of(row);
        if !matches!(state, RowStrava::Open | RowStrava::HandedOver) {
            return None;
        }
        Some(HistoryAction::Upload {
            sidecar: row.sidecar.clone(),
            tcx: row.tcx.clone(),
            name: row.name.clone(),
            what: row.describe(),
            handed_over: row.handed_over.as_ref().map(|hand| hand.at_unix),
        })
    }

    /// What a row says about Strava.
    fn state_of(&self, row: &Row) -> RowStrava {
        if row.uploading {
            return RowStrava::Uploading;
        }
        match &row.strava {
            // Strava's own answer comes first: a ride it named is on Strava, whatever was handed over before.
            Some(upload) => RowStrava::Uploaded(upload.activity_id),
            // Nothing from Strava — but the app remembers taking the file to the upload page by hand. That is
            // not "on Strava" and is not "open" either: the hand-over square has done its work.
            None if row.handed_over.is_some() => RowStrava::HandedOver,
            // A ride nobody rode is not "open" to Strava: it never will be, whatever the rider presses. The
            // two facts above come first on purpose — a sidecar that somehow *does* carry an upload (an older
            // build, a hand-edited file) is still the truth about Strava, and a lock in place of a tick would
            // hide a ride the rider can find on Strava.
            None if row.simulated => RowStrava::Simulated,
            None => RowStrava::Open,
        }
    }

    /// Say that the upload of one ride is running (or is not any more).
    ///
    /// The page that owns the list calls this when it hands the job over and again when Strava answers, so
    /// the row's own control is the thing that changes — not a line somewhere else on the page.
    pub fn uploading(&mut self, sidecar: &Path, yes: bool) {
        if yes {
            self.inflight.insert(sidecar.to_path_buf());
        } else {
            self.inflight.remove(sidecar);
        }
        for row in &mut self.rows {
            if row.sidecar == sidecar {
                row.uploading = yes;
            }
        }
    }

    /// What a ride in the list can be ridden again as.
    fn picked_from(&self, ride: &RideEntry, name: String) -> Picked {
        if let Some((_, profile)) = self
            .profile_ids
            .iter()
            .find(|(id, _)| *id == ride.meta.route_id)
        {
            return Picked::Profile(profile.clone());
        }
        // The ride's own track is the route that was ridden, so it is rideable as long as the file is
        // there at all — and the file is what the list was just read from. A **workout** ride says so, and
        // brings the prescription it was ridden to along, because picking it again means picking that
        // workout (the recorded track of a workout is not a road).
        Picked::File {
            path: ride.tcx.clone(),
            name,
            workout: ride.meta.workout,
            prescription: ride.meta.prescription.clone(),
        }
    }

    /// The shape of one ride, as its picture draws it: one gradient per column.
    ///
    /// A ride on a built-in session is drawn from the **definition** — the same numbers the start screen's
    /// route list draws, so a session looks the same in both lists — while a ride on a file has no
    /// definition and no shape in its sidecar, and its own TCX has to be read back. That read is why the
    /// file pictures are kept: a directory of rides costs what it costs once, not once per opening.
    fn picture_of(&mut self, ride: &RideEntry, config: &Config) -> Vec<f64> {
        if let Some((_, profile)) = self
            .profile_ids
            .iter()
            .find(|(id, _)| *id == ride.meta.route_id)
        {
            return crate::ui::profile::preview_grades(profile.distance_m(), |distance| {
                profile.grade_at(distance)
            });
        }
        if let Some(picture) = self.pictures.get(&ride.tcx) {
            return picture.clone();
        }
        let picture = crate::route::load::load(&ride.tcx)
            .map(|route| {
                let elevation =
                    crate::route::profile::ElevationProfile::from_route(&route, &config.profile);
                crate::ui::profile::preview_grades(elevation.total_distance_m, |distance| {
                    elevation
                        .at_distance(distance)
                        .map(|reading| reading.gradient_pct)
                        .unwrap_or(0.0)
                })
            })
            .unwrap_or_default();
        self.pictures.insert(ride.tcx.clone(), picture.clone());
        picture
    }

    /// Draw the list and say what the rider asked for.
    ///
    /// `pickable` is whether a row **does** something when it is picked: on the start screen the list is
    /// where a rider goes back to a route they have ridden, so a picked row hands that route over; inside a ride
    /// a picked row is only marked, because ending the ride in progress is not what `enter` should mean.
    ///
    /// The table takes the whole width of the drawing area the map would have, because a table that stops
    /// halfway across the window is a table the eye has to hunt through. Every column but the name is as
    /// wide as the widest value in it; the name takes what is left over and gives way — its picture first,
    /// then its own width — when the window is narrow. The heading row sits outside the scrolling.
    pub fn show(&mut self, ui: &mut Ui, config: &Config, pickable: bool) -> HistoryAction {
        let mut action = HistoryAction::None;
        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        let units = Units::from_name(&config.ui.units);
        let font = FontId::proportional(ROW_PT * scale);
        let row_colour = ui.visuals().text_color();
        let head_colour = ui.visuals().weak_text_color();

        if pickable {
            let mut move_by = 0i64;
            ui.input(|input| {
                if input.key_pressed(egui::Key::Escape) {
                    action = HistoryAction::Close;
                }
                if input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::J) {
                    move_by += 1;
                }
                if input.key_pressed(egui::Key::ArrowUp) || input.key_pressed(egui::Key::K) {
                    move_by -= 1;
                }
            });
            // Nothing else: the two things a row can be acted on are its **own** buttons, and neither of
            // them has a key. `d` and `u` were there for one round and are gone — a key nobody can see is a
            // shortcut for whoever wrote it, and the delete sitting one keystroke away from the resistance
            // it means while riding is not a thing to keep.
            if move_by != 0 && !self.rows.is_empty() {
                let last = self.rows.len() - 1;
                self.selected = if move_by < 0 {
                    self.selected
                        .saturating_sub(move_by.unsigned_abs() as usize)
                } else {
                    (self.selected + move_by as usize).min(last)
                };
            }
        }

        ui.add_space(14.0);
        ui.label(
            egui::RichText::new("History")
                .size(TITLE_PT * scale)
                .strong(),
        );
        ui.add_space(crate::ui::style::TITLE_GAP_PT * scale);
        // The count and the distance are a **caption for the table** below, not a second heading: small, at the
        // right end, and close above the line the table starts under. Beside the big title it read as part of
        // the heading and stood where the table's own right-aligned numbers are read against.
        //
        // Inside a `horizontal` on purpose: `with_layout(right_to_left)` on its own takes the whole rest of the
        // panel, height included, and pushes out everything that follows (trap 39 in the project's own list).
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} rides - {} in total",
                        self.rides.len(),
                        units.format_distance(
                            self.rides.iter().map(|ride| ride.meta.distance_m).sum()
                        )
                    ))
                    .size(crate::ui::style::FOOTNOTE_PT * scale)
                    .weak(),
                );
            });
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(6.0);
        if self.failed.is_some() {
            return action;
        }
        if self.rows.is_empty() {
            ui.label(
                egui::RichText::new("no rides yet - a finished ride lands here")
                    .size(crate::ui::style::FOOTNOTE_PT * scale)
                    .weak(),
            );
        }

        // The foot of the page **before** the table, because a panel takes its space before the content is
        // laid out: a list of a hundred rides would otherwise push the two things a rider can do here off
        // the bottom of the window, which is how this page was reported ("der gelbe Button ist nicht ganz
        // sichtbar"). The settings page keeps its footnote the same way.
        // The page's controls and its lines live in the bottom strip, through the shared helper: what a
        // rider can do here (take a route, leave) sits in the same corner as on every other page.
        // The foot keeps what belongs to the **page**: taking a route, and the way out. Deleting and
        // uploading moved into the row itself — each has its own column and its own square there, so the
        // foot no longer offers an action that only ever applies to the row under the marker.
        let (pick, back) =
            crate::ui::style::foot_panel(ui, "history-foot", &mut self.foot_height, |ui| {
                // A ride that cannot be read is named, not hidden: the file is on disk, so a rider who
                // sees the count and not the ride would ask.
                // A fault, and a ride that cannot be read, are status lines like everything else in a
                // foot: same size, same corner — the colour is what makes them a fault.
                // What the page itself has to say — that a ride was deleted — sits here, above the controls
                // it is an answer to, like every page's small status line.
                if let Some(status) = &self.status {
                    crate::ui::style::status_line(ui, status, scale);
                }
                if let Some(failed) = &self.failed {
                    crate::ui::style::status_error(
                        ui,
                        &format!("the ride directory could not be read: {failed}"),
                        scale,
                    );
                }
                for broken in &self.unreadable {
                    crate::ui::style::status_error(ui, &format!("unreadable: {broken}"), scale);
                }
                // The air between a fault line and the controls is the same the row keeps to the note below
                // it — and only when there *is* something above: `foot_panel` has already put the page's own
                // inset above the first row, and a second gap on top of it would make this page's foot sit
                // lower than every other page's.
                if self.status.is_some() || self.failed.is_some() || !self.unreadable.is_empty() {
                    ui.add_space(6.0);
                }
                let mut pick = false;
                let mut back = false;
                ui.horizontal(|ui| {
                    // The way back with the mouse, and the same key the page answers to: `esc` on the start
                    // screen, `h` inside a ride. The shared helper, so it is the same button on every page of
                    // the app — and at the **left** end of the foot on every page too: everything about
                    // leaving stands over there, and what the page itself does where the hand lands.
                    back = crate::ui::style::back_button(
                        ui,
                        if pickable { "esc" } else { "h" },
                        scale,
                    );
                    if pickable {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // "Choose", like a picker's button and not "Ride it again": picking a row names
                            // the route the rider is about to ride, and the ride itself is started on the
                            // home screen (which asks first).
                            pick = crate::ui::style::shortcut(
                                crate::ui::style::action_button_with_icon(
                                    ui,
                                    !self.rows.is_empty(),
                                    crate::ui::icons::CHOOSE,
                                    "Choose",
                                    scale,
                                ),
                                "Enter",
                                scale,
                            )
                            .clicked();
                        });
                    }
                });
                // And that is all: the keys line and the path line under the buttons are gone from this page too
                // („kann Raus - ist nicht immer wahr und jetzt unnötig"). What the keys do is the two buttons
                // right here and the table above; where the rides live is not a question this page is opened
                // for. A **fault** above the buttons stays — that one is the page's own state, not a hint.
                (pick, back)
            });

        // The table itself: the heading row, the rows, and what the pointer did to them — one drawing for
        // every list in the app, so the ride list and the route pickers cannot drift apart.
        // What every row says about Strava, worked out once for the frame: the buttons are drawn from this
        // and the table reserves their room from it, so the two can never disagree about which row is which.
        let states: Vec<RowStrava> = self.rows.iter().map(|row| self.state_of(row)).collect();
        // The actions this table offers, in the order they stand at the right end of a row. The archive is
        // the start screen's to change — so a list inside a ride offers neither — and the upload is only
        // there while `[strava] enabled` is on.
        let mut actions: Vec<RowAction> = Vec::new();
        if pickable && config.strava.enabled {
            actions.push(RowAction::Upload);
        }
        if pickable {
            // The **manual** hand-off is the way for somebody **without an API application**, so it is the
            // fallback and not a second option beside the API square: it is shown only where the API upload
            // is switched off. Two squares that both mean "goes to Strava" would ask the rider to choose
            // between two things he cannot tell apart; the switch in `[strava]` is the choice.
            if !config.strava.enabled {
                actions.push(RowAction::HandOver);
            }
            // The picture needs no Strava and no account: it is drawn from the ride's own files. It is here
            // — and only here — because the archive is the page's to work on, exactly like its two
            // neighbours.
            actions.push(RowAction::Picture);
            actions.push(RowAction::Delete);
        }
        let mut columns: Vec<Column> = COLUMNS.to_vec();
        for action in &actions {
            columns.push(action.column());
        }
        let controls = RowButtons {
            states: &states,
            actions: &actions,
            fault: crate::ui::style::FAULT,
            dim: ui.visuals().weak_text_color(),
        };
        let outcome = table::show(
            ui,
            &columns,
            &self.rows,
            pickable.then_some(self.selected),
            &font,
            row_colour,
            head_colour,
            config.profile.steep_max_pct,
            // The whole drawing area: nine columns earn every pixel of it.
            f32::INFINITY,
            &mut self.widths,
            &controls,
        );
        // A press on one of a row's own controls asks about **that** row and **that** action — and only
        // that row is selected with it, because the question has to name what the rider pressed.
        if let Some((row, control)) = outcome.control {
            self.selected = row;
            if let Some(asked) = actions.get(control).and_then(|action| match action {
                RowAction::Upload => self.upload_action(),
                RowAction::HandOver => self.hand_over_action(),
                RowAction::Picture => self.picture_action(),
                RowAction::Delete => Some(self.delete_action()),
            }) {
                action = asked;
            }
        }
        if let Some(index) = outcome.clicked {
            self.selected = index;
        }
        if let Some(index) = outcome.double_clicked.filter(|_| pickable) {
            self.selected = index;
            action = HistoryAction::Pick(self.rows[index].picked.clone());
        }

        let entered = pickable
            && ui.input(|input| {
                input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
            });
        if back {
            action = HistoryAction::Close;
        } else if action != HistoryAction::None {
            // What a row's own button asked for stands: a press on it is not a press on the row, and nothing
            // below may turn it into a pick.
        } else if (entered || pick) && !self.rows.is_empty() {
            action = HistoryAction::Pick(self.rows[self.selected].picked.clone());
        }
        action
    }
}

/// Which of a row's actions a control is.
///
/// A list rather than fixed places, because a table does not always offer all of them: the archive is the
/// start screen's to change, and the API upload droppt out when `[strava] enabled` is off — so "the first
/// control" is the manual hand-off when the upload is not there, and an index alone would be a second answer
/// to which button was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowAction {
    /// Through the API: the app hands the ride over and reads the answer.
    Upload,
    /// By hand: the app shows the ride's own file and opens Strava's upload page.
    HandOver,
    Picture,
    Delete,
}

impl RowAction {
    /// The column this action stands in: its heading says what the square below it does.
    fn column(self) -> Column {
        match self {
            RowAction::Upload => UPLOAD_COLUMN,
            RowAction::HandOver => HAND_COLUMN,
            RowAction::Picture => PICTURE_COLUMN,
            RowAction::Delete => DELETE_COLUMN,
        }
    }
}

/// The controls at the right end of every row: the ride's **own** ways out of the archive — to Strava through
/// the API, to Strava by hand, its picture, and its bin.
///
/// They are not widgets but painted squares, because the row they stand in is one allocated rect with a
/// click sense ([`crate::ui::table::RowControls`]); each is a column of the table, so the two are told
/// apart by **where** they stand rather than by a word beside them — the word lives in the heading above
/// and in the tooltip.
///
/// The look follows the app's controls: a [`crate::ui::style::Plate`] while there is something to press,
/// the mark in the colour the action is written in (the delete in the fault red, the upload in the app's
/// grey), and a control with nothing left to do — a ride Strava already has, an upload on its way — drawn
/// greyed with a plate that cannot be pressed.
struct RowButtons<'a> {
    /// What every row says about Strava, in the order of the table's rows.
    states: &'a [RowStrava],
    /// The actions this table offers, in the order they stand in its columns.
    actions: &'a [RowAction],
    /// The colour the delete's mark is drawn in — handed in because a painted control has no widget to read
    /// a colour from, and the app's faults are written in exactly one red.
    fault: Color32,
    /// The quiet tone a control wears when it cannot be pressed.
    dim: Color32,
}

impl RowButtons<'_> {
    fn action(&self, control: usize) -> Option<RowAction> {
        self.actions.get(control).copied()
    }

    /// Whether this control is a button **in this row**: the delete always is (it asks first anyway), the
    /// hand-over only while nothing is on Strava and nothing is on its way, and the API upload also while the
    /// file was handed over by hand — the app cannot know whether the rider finished in the browser, so the
    /// upload stays possible and its question warns.
    fn pressable(&self, row: usize, control: usize) -> bool {
        match self.action(control) {
            Some(RowAction::Upload) => matches!(
                self.states.get(row),
                Some(RowStrava::Open | RowStrava::HandedOver)
            ),
            Some(RowAction::HandOver) => self.states.get(row) == Some(&RowStrava::Open),
            // The simulated ride's square is drawn, but it is a **plate with a lock**, never a button:
            // `RowStrava::Simulated` is not in either list above, so neither the cloud nor the file is ever
            // offered for it.
            // The picture is drawn from the ride's own files whatever Strava knows about it — before an
            // upload as much as after — and the delete asks before it acts, so both are always offered.
            Some(RowAction::Picture) | Some(RowAction::Delete) => true,
            None => false,
        }
    }

    /// The mark: the upload's own pictogram until Strava has the ride — then the tick that says so — the file's
    /// own pictogram for the hand-over, and the bin for the delete.
    ///
    /// The tick is drawn **once**, on the API square: it says "this ride is on Strava", and a second tick beside
    /// it would say the same thing twice — a greyed file square beside it already says "nothing left to hand
    /// over".
    fn mark(&self, row: usize, control: usize) -> egui_material_icons::MaterialIcon {
        match self.action(control) {
            // A simulated ride wears the **lock** on both ways up — the same symbol on either square, because
            // the reason is the same one and the rider's answer is the same: there is no way to Strava from
            // here. Without it the two would be a grey cloud and a grey file, which read as "not now".
            Some(RowAction::Upload | RowAction::HandOver)
                if self.states.get(row) == Some(&RowStrava::Simulated) =>
            {
                crate::ui::icons::LOCKED
            }
            Some(RowAction::Upload) => match self.states.get(row) {
                Some(RowStrava::Uploaded(_)) => crate::ui::icons::OK,
                _ => crate::ui::icons::UPLOAD,
            },
            Some(RowAction::HandOver) => crate::ui::icons::UPLOAD_FILE,
            Some(RowAction::Picture) => crate::ui::icons::PICTURE,
            _ => crate::ui::icons::DELETE,
        }
    }

    /// The colour the mark is drawn in: the action's own, greyed where it cannot be pressed.
    fn colour(&self, row: usize, control: usize) -> Color32 {
        if !self.pressable(row, control) {
            return self.dim;
        }
        match self.action(control) {
            Some(RowAction::Delete) => self.fault,
            _ => crate::ui::style::GREY,
        }
    }
}

impl crate::ui::table::RowControls for RowButtons<'_> {
    fn count(&self) -> usize {
        self.actions.len()
    }

    fn width(&self, _ui: &Ui, scale: f32, _control: usize) -> f32 {
        ROW_PT * scale * crate::ui::table::CONTROL_SIDE_OF_TEXT
    }

    fn enabled(&self, row: usize, control: usize) -> bool {
        self.pressable(row, control)
    }

    /// What the pointer is told — and it says **what happens**, not which key does it: this page's keys are
    /// its two buttons and nothing else, so a tooltip naming one would name something that is not there.
    fn tip(&self, row: usize, control: usize) -> Option<String> {
        // What the lock says: the one sentence a rider needs, and it names the ride's own origin, so "why
        // can this one not go up?" is answered where the question is asked. Both ways up say it, because both
        // wear the lock.
        if self.states.get(row) == Some(&RowStrava::Simulated)
            && matches!(
                self.action(control),
                Some(RowAction::Upload | RowAction::HandOver)
            )
        {
            return Some(
                "This ride was driven by the app, not ridden (--simulate, or a window without hardware) - its numbers were never ridden, so it cannot be uploaded to Strava"
                    .to_string(),
            );
        }
        match self.action(control)? {
            RowAction::Upload => Some(match self.states.get(row) {
                Some(RowStrava::Uploaded(_)) => "This ride is already on Strava".to_string(),
                Some(RowStrava::Uploading) => "Uploading this ride to Strava…".to_string(),
                // Still offered — the app cannot know whether the rider finished in the browser — but it says
                // what it knows first, so a second copy is a decision and not an accident.
                Some(RowStrava::HandedOver) => {
                    "Uploads this ride to Strava - its file was already taken to the upload page by hand, so only do this if it did not arrive"
                        .to_string()
                }
                _ => "Uploads this ride to Strava".to_string(),
            }),
            RowAction::HandOver => Some(match self.states.get(row) {
                Some(RowStrava::Uploaded(_)) => "This ride is already on Strava".to_string(),
                Some(RowStrava::Uploading) => "Uploading this ride to Strava…".to_string(),
                Some(RowStrava::HandedOver) => {
                    "This ride's file was already taken to Strava's upload page by hand - this app cannot tell whether it arrived"
                        .to_string()
                }
                _ => {
                    "Shows this ride's file in the file manager and opens Strava's upload page - pick it there with Choose files, nothing is sent from here"
                        .to_string()
                }
            }),
            RowAction::Picture => Some(match self.states.get(row) {
                // The page is opened **only** where the ride has one: an id Strava answered the upload with.
                // Without it there is nothing to open, and the square stays what it always was — a way to
                // the file itself.
                Some(RowStrava::Uploaded(Some(_))) => {
                    "Draws this ride's picture, shows it in the file manager and opens the activity on Strava - drag it onto the Media box"
                        .to_string()
                }
                _ => {
                    "Draws this ride's picture and shows it in the file manager - drag it onto the activity on Strava"
                        .to_string()
                }
            }),
            RowAction::Delete => {
                Some("Deletes this ride: its ride file, its record and its journal".to_string())
            }
        }
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        row: usize,
        control: usize,
        hovered: bool,
        scale: f32,
    ) {
        use crate::ui::style::Plate;
        let pressable = self.pressable(row, control);
        crate::ui::style::control_plate(
            painter,
            rect,
            match (pressable, hovered) {
                (false, _) => Plate::Disabled,
                (true, false) => Plate::Resting,
                (true, true) => Plate::Hovered,
            },
        );
        crate::ui::style::control_mark(
            painter,
            rect,
            self.mark(row, control),
            ROW_PT * scale,
            self.colour(row, control),
        );
    }
}

/// The ride list's rows, as the shared table draws them.
impl table::Rows for Vec<Row> {
    fn len(&self) -> usize {
        self.as_slice().len()
    }
    fn cells(&self, row: usize) -> &[String] {
        &self[row].cells
    }
    fn thumb(&self, row: usize) -> Thumb<'_> {
        // The same two answers the picker's tables give: a workout is pictured by its prescription (its own,
        // kept in the sidecar), everything else by its gradients.
        match &self[row].prescription {
            Some(workout) => Thumb::Workout(workout),
            None => Thumb::Grades(&self[row].picture),
        }
    }
    fn coloured_cells(&self, row: usize) -> Vec<(usize, Color32)> {
        let mut coloured = Vec::with_capacity(1);
        if let Some(colour) = self[row].gap_colour {
            coloured.push((GAP_COLUMN, colour));
        }
        coloured
    }

    /// What the row says about itself on the hover, where there is nothing on the row to show it.
    ///
    /// A workout ride is told apart by its **picture** — a prescription rather than a gradient — so the name
    /// needs no colour of its own. That was tried and taken back out: the picked row is the app's amber plate,
    /// and an amber name on it is yellow on yellow. What is left over is the one case a picture cannot cover:
    /// a workout whose prescription is not in the ride's files (recorded before the app kept one), which would
    /// otherwise look exactly like a route ride whose route file has gone.
    fn hint(&self, row: usize) -> Option<&str> {
        let row = &self[row];
        (row.workout && row.prescription.is_none()).then_some(
            "a workout - the ride's own files do not hold the prescription it was ridden to (recorded \
             before the app kept one)",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{RideMeta, RideSummary};
    use crate::ui::profile::PREVIEW;
    use crate::ui::table::RowControls;
    use egui::{Event, Key, Rect, pos2, vec2};

    /// A config with a data directory of its own, emptied first, and that directory's `rides/`.
    fn scratch(name: &str) -> (Config, PathBuf) {
        let dir = std::env::temp_dir().join(format!("rustbike-history-list-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        let rides = dir.join("rides");
        std::fs::create_dir_all(&rides).expect("the rides directory");
        let mut config = Config::default();
        config.paths.data_dir = dir.to_string_lossy().to_string();
        (config, rides)
    }

    /// A sidecar in a rides directory, and a route standing in for the ride's own TCX.
    fn write_ride(
        rides: &Path,
        stem: &str,
        name: &str,
        route_id: &str,
        started: f64,
        distance_m: f64,
    ) {
        let mut meta = RideMeta::new(
            route_id.into(),
            Some(name.into()),
            started,
            1.0,
            true,
            1200.0,
            100.0,
        );
        meta.distance_m = distance_m;
        meta.summary = RideSummary {
            samples: 15,
            avg_power_w: Some(187.0),
            max_power_w: Some(412),
            avg_heart_rate_bpm: Some(142.0),
            ascent_m: 300.0,
            ..RideSummary::default()
        };
        std::fs::write(
            rides.join(format!("{stem}.meta.json")),
            serde_json::to_string(&meta).expect("serialise the sidecar"),
        )
        .expect("write the sidecar");
        let route = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/route.gpx");
        std::fs::copy(route, rides.join(format!("{stem}.tcx"))).expect("stand in a route");
    }

    /// Open a list the way the screens do: with the book read, because the sessions a ride can be
    /// recognised by come out of it.
    fn loaded(screen: &mut HistoryScreen, config: &Config, dir: &std::path::Path) {
        let book = crate::profiles::Profiles::load(config);
        screen.load(config, dir, &book);
    }

    /// The archive of two rides, one on a built-in session and one on a file — both ways of finding a
    /// route back are then in the list. Returns the config and the session the first ride was on.
    fn two_rides(name: &str) -> (Config, TrainingProfile) {
        let (config, rides) = scratch(name);
        let sessions = crate::profiles::shipped();
        let built_in = sessions
            .iter()
            .find(|profile| profile.name.starts_with("Flat"))
            .expect("the flat session");
        let book = crate::profiles::Profiles::load(&config);
        let id = book
            .by_route_id(&config.profile)
            .into_iter()
            .find(|(_, profile)| profile.name.starts_with("Flat"))
            .map(|(id, _)| id)
            .expect("its route id");
        write_ride(
            &rides,
            "ride-flat",
            &built_in.name,
            &id,
            1_700_000_000.0,
            20_000.0,
        );
        write_ride(
            &rides,
            "ride-file",
            "Somewhere else",
            "not-a-profile",
            1_600_000_000.0,
            5_400.0,
        );
        (config, built_in.clone())
    }

    /// The count and the total are a **caption for the table**: small, at the right end, and close above the
    /// line the table starts under — and not a second heading beside the title, where it stood and where it took
    /// the width the table's own right-aligned numbers are read against.
    #[test]
    fn the_count_and_the_total_are_a_right_aligned_caption_above_the_table() {
        let (config, _) = two_rides("caption");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &config.data_dir().join("rides"));
        let ctx = crate::ui::style::headless_context();
        let _ = frame(&ctx, &mut screen, &config, true, vec![]);
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let all = texts(&shapes);

        let caption = all
            .iter()
            .find(|text| text.galley.text().ends_with("in total"))
            .expect("the count and the total are drawn");

        // Small: the foot's size (`FOOTNOTE_PT`, ten points before the rider's scaling), not the body's — a
        // line of body text here was a second heading.
        assert!(
            caption.galley.size().y < 22.0,
            "the caption is drawn small: {:?} for {:?}",
            caption.galley.size(),
            caption.galley.text()
        );

        // Right-aligned: `pos` is what the label was anchored at, and here that is the right end of the line
        // the table stands on — so caption and table end on the same edge.
        let line = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::LineSegment { points, .. } if points[1].x - points[0].x > 500.0 => {
                    Some(points[0].y)
                }
                _ => None,
            })
            .fold(f32::INFINITY, f32::min);
        assert!(line.is_finite(), "the line under the heading is drawn");
        assert!(
            (caption.pos.x - 1400.0).abs() < 1.0,
            "the caption ends on the table's right edge: anchored at {}",
            caption.pos.x
        );

        // And it hangs **close above that line**: the air under it is a few pixels, not the heading's own gap —
        // that is what makes it the table's caption rather than a line of its own.
        let gap = line - (caption.pos.y + caption.galley.size().y);
        assert!(
            (2.0..14.0).contains(&gap),
            "the caption hangs {gap} px above the line at {line}"
        );

        // The foot of this page keeps no hint lines: neither the keys nor where the rides live.
        for gone in ["up/down read the rows", "the files live in"] {
            assert!(
                !all.iter().any(|text| text.galley.text().contains(gone)),
                "{gone:?} is gone from this page's foot"
            );
        }
    }

    /// One frame of the list on a context of its own, handing back what it drew and what it asked for.
    fn frame(
        ctx: &egui::Context,
        screen: &mut HistoryScreen,
        config: &Config,
        pickable: bool,
        events: Vec<Event>,
    ) -> (Vec<egui::epaint::ClippedShape>, HistoryAction) {
        let mut action = HistoryAction::None;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))),
                events,
                ..Default::default()
            },
            |ui| {
                action = screen.show(ui, config, pickable);
            },
        );
        // Nothing in these tests looks at the textures, and epaint insists that they are handled.
        output.textures_delta.clear();
        (output.shapes, action)
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }
    }

    /// The square plates the rows' own buttons are drawn as: the app's radius **and** as wide as they are
    /// tall. They are the only squares on this page — the foot's two buttons are broad and the row's own
    /// plate has egui's own radius — so a test presses exactly what the app drew rather than a position it
    /// worked out for itself.
    fn buttons(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
        let mut found: Vec<Rect> = shapes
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
        // Left to right, top to bottom: the upload stands before the delete in a row.
        found.sort_by(|a, b| {
            a.center()
                .y
                .total_cmp(&b.center().y)
                .then(a.center().x.total_cmp(&b.center().x))
        });
        found
    }

    /// Every drawn glyph of one pictogram, with the colour it was drawn in.
    /// The control a mark stands in.
    ///
    /// A glyph is drawn **inside** its square, so the square that contains it is the button it belongs to —
    /// which is how a test names a button by **what it draws** instead of by a position in a list of
    /// controls ([[rustbike-pitfalls]] Nr. 68: with three controls in a row, an index is a second answer to
    /// which one it is).
    fn square_of(squares: &[Rect], mark: egui::Pos2) -> Rect {
        squares
            .iter()
            .copied()
            .find(|square| square.contains(mark))
            .unwrap_or_else(|| panic!("no square holds the mark at {mark:?}: {squares:?}"))
    }

    fn glyphs(
        shapes: &[egui::epaint::ClippedShape],
        icon: egui_material_icons::MaterialIcon,
    ) -> Vec<(egui::Pos2, Color32)> {
        texts(shapes)
            .into_iter()
            .filter(|text| text.galley.text() == icon.codepoint)
            .map(|text| (text.pos, text.fallback_color))
            .collect()
    }

    /// Press and release at one point, over three frames — the shape every click in these tests has.
    fn click(
        ctx: &egui::Context,
        screen: &mut HistoryScreen,
        config: &Config,
        pickable: bool,
        at: egui::Pos2,
    ) -> HistoryAction {
        let _ = frame(ctx, screen, config, pickable, vec![Event::PointerMoved(at)]);
        let _ = frame(
            ctx,
            screen,
            config,
            pickable,
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
        );
        let (_, action) = frame(
            ctx,
            screen,
            config,
            pickable,
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        );
        action
    }

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::epaint::TextShape> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// The plates the pictures are drawn on — one per ride, in the order they were drawn.
    fn plates(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::profile::PREVIEW_BG
                        && (rect.rect.size() - PREVIEW).length() < 1.0 =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect()
    }

    /// The history is a **table**: the numbers line up so that a column can be read down its length, the
    /// headings say what a column is, the table takes the whole width of the drawing area, and every row
    /// carries the picture of the ride that was ridden.
    #[test]
    fn the_list_is_a_table_whose_columns_line_up() {
        let (config, _) = two_rides("table");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &config.data_dir().join("rides"));
        assert_eq!(screen.rides(), 2, "both sidecars are read");
        let (shapes, _) = frame(
            &crate::ui::style::headless_context(),
            &mut screen,
            &config,
            false,
            vec![],
        );
        let drawn = texts(&shapes);

        // Every ride has its picture: one from the built-in definition, one read back out of the TCX.
        let plates = plates(&shapes);
        assert_eq!(plates.len(), 2, "one picture per ride: {plates:?}");
        for plate in &plates {
            assert!(
                (plate.size() - PREVIEW).length() < 1.0,
                "the picture is {plate:?}, expected {PREVIEW:?}"
            );
        }

        // The headings say what the columns are ...
        let find = |needle: &str| -> Vec<egui::epaint::TextShape> {
            drawn
                .iter()
                .filter(|text| text.galley.text() == needle)
                .cloned()
                .collect()
        };
        for heading in [
            "when", "route", "distance", "time", "avg W", "max W", "bpm", "up", "gap",
        ] {
            assert_eq!(find(heading).len(), 1, "the heading {heading:?} is missing");
        }
        // ... and the numbers are right-aligned: the two rides' distances end on the same edge, with
        // numbers of different lengths, which is the whole reason for a table.
        let right = |text: &egui::epaint::TextShape| text.pos.x + text.galley.size().x;
        let long = find("20.00 km");
        let short = find("5.40 km");
        assert_eq!(
            (long.len(), short.len()),
            (1, 1),
            "both distances are drawn"
        );
        assert!(
            (right(&long[0]) - right(&short[0])).abs() < 0.5,
            "the distance column is not aligned: {} and {}",
            right(&long[0]),
            right(&short[0])
        );
        // The rides are named with the same left edge, and the name sits to the right of the picture that
        // belongs to it.
        let names = find("Somewhere else");
        assert_eq!(names.len(), 1, "the file ride is named");
        assert!(
            names[0].pos.x >= plates[0].right(),
            "the name starts at {}, the picture ends at {}",
            names[0].pos.x,
            plates[0].right()
        );
        // And the table runs to the right edge of its drawing area, give or take the strip kept free for the
        // floating scroll bar and the air the row keeps inside its own right edge.
        let widest = drawn.iter().map(right).fold(0.0f32, f32::max);
        let area = 1400.0 - crate::ui::table::SCROLLBAR_ROOM - crate::ui::table::ROW_PAD_X;
        assert!(
            widest > area - 8.0,
            "the table stops at {widest:.1} in {area:.1} of area"
        );
    }

    /// What the list says about itself — that there is nothing in it, that a sidecar could not be read, and
    /// what the keys do — is a **status line**, the same small line every screen keeps in its foot: the
    /// same size, in the bottom corner, and smaller than the rides it is about.
    #[test]
    fn the_list_speaks_in_the_same_small_line_as_every_screen() {
        let (config, rides) = scratch("messages");
        write_ride(
            &rides,
            "ride-good",
            "Somewhere",
            "not-a-profile",
            1_700_000_000.0,
            12_400.0,
        );
        std::fs::write(rides.join("ride-broken.meta.json"), "{ not a sidecar")
            .expect("write a sidecar that cannot be read");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &config.data_dir().join("rides"));
        assert_eq!(screen.unreadable(), 1, "the broken sidecar is counted");

        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        let (shapes, _) = frame(
            &crate::ui::style::headless_context(),
            &mut screen,
            &config,
            false,
            vec![],
        );
        let size_of = |starts: &str| -> f32 {
            texts(&shapes)
                .iter()
                .find(|text| text.galley.text().starts_with(starts))
                .map(|text| text.galley.job.sections[0].format.font_id.size)
                .unwrap_or_else(|| panic!("nothing in the list starts with {starts:?}"))
        };
        assert_eq!(
            size_of("unreadable:"),
            crate::ui::style::FOOTNOTE_PT * scale,
            "a fault is a status line like the others"
        );
        assert_eq!(size_of("Somewhere"), ROW_PT * scale);
        assert!(
            size_of("unreadable:") < size_of("Somewhere"),
            "a status line is smaller than the list it is about"
        );

        // The same for a list with nothing in it.
        let (empty, _) = scratch("empty");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &empty, &empty.data_dir().join("rides"));
        let (shapes, _) = frame(
            &crate::ui::style::headless_context(),
            &mut screen,
            &empty,
            false,
            vec![],
        );
        let said = texts(&shapes)
            .iter()
            .find(|text| text.galley.text().starts_with("no rides yet"))
            .map(|text| text.galley.job.sections[0].format.font_id.size)
            .expect("the empty list says so");
        assert_eq!(
            said,
            crate::ui::style::FOOTNOTE_PT * config.ui.text_scale.clamp(0.6, 4.0),
            "what the list says about itself is a status line"
        );
    }

    /// The foot of the page is inside the window whatever the list does: a full archive cannot push the
    /// two things a rider can do here off the bottom — "der gelbe Button ist nicht ganz sichtbar". The
    /// table gives way instead, and the rides that do not fit are the ones that scroll.
    #[test]
    fn a_full_archive_does_not_push_the_buttons_out_of_the_window() {
        let (config, rides) = scratch("full");
        for index in 0..40 {
            write_ride(
                &rides,
                &format!("ride-{index:02}"),
                &format!("Route {index:02}"),
                "not-a-profile",
                1_700_000_000.0 - index as f64 * 3600.0,
                10_000.0 + index as f64,
            );
        }
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &config.data_dir().join("rides"));
        assert_eq!(screen.rides(), 40);
        // The first frame is laid out with the foot of the page unmeasured — egui sizes a panel from the
        // height it had last frame — so the list asks for the frame that settles it instead of leaving the
        // buttons outside the window. That request is the fix for the report, so it is asserted.
        let ctx = crate::ui::style::headless_context();
        let (_, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        assert!(
            ctx.has_requested_repaint(),
            "the list asks for the frame that settles its foot"
        );
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);

        // The foot's own buttons, found by **their words** rather than by every plate of the app's radius:
        // the upload button at the end of a row wears that same plate, and counting it as a foot button
        // would let this guard pass while the real buttons were pushed out of the window.
        let plates_of = |shapes: &[egui::epaint::ClippedShape]| -> Vec<Rect> {
            ["Choose", "Back"]
                .iter()
                .map(|word| {
                    let text = texts(shapes)
                        .into_iter()
                        .find(|text| text.galley.text() == *word)
                        .unwrap_or_else(|| panic!("the {word} button is drawn"));
                    let at = text.pos + vec2(4.0, 4.0);
                    shapes
                        .iter()
                        .find_map(|clipped| match &clipped.shape {
                            egui::Shape::Rect(rect)
                                if rect.corner_radius == egui::CornerRadius::same(6)
                                    && rect.rect.contains(at) =>
                            {
                                Some(rect.rect)
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| panic!("{word} stands on a plate"))
                })
                .collect()
        };
        let buttons = plates_of(&shapes);
        assert!(
            buttons.len() >= 2,
            "the two buttons of the foot are drawn: {buttons:?}"
        );
        for button in &buttons {
            assert!(
                button.max.y <= 900.0 && button.min.y >= 0.0,
                "a button is outside the window: {button:?}"
            );
        }
        // And the table stops above them: what does not fit is what scrolls, not the buttons. A row that
        // is cut off at the bottom of the scrolling area is still laid out whole, so what has to stay above
        // the foot is where egui *clips* the rows, not where their rectangles happen to end.
        let top_of_the_buttons = buttons
            .iter()
            .fold(900.0f32, |top, rect| top.min(rect.min.y));
        for clipped in &shapes {
            if let egui::Shape::Rect(rect) = &clipped.shape
                && rect.fill == crate::ui::profile::PREVIEW_BG
            {
                assert!(
                    clipped.clip_rect.max.y <= top_of_the_buttons + 1.0,
                    "a picture is drawn over the foot of the page: {:?} in {:?}",
                    rect.rect,
                    clipped.clip_rect
                );
            }
        }
        // The way back is here too, with the mouse.
        let back = texts(&shapes)
            .iter()
            .any(|text| text.galley.text() == "Back");
        assert!(back, "the list offers a way back");

        // And the foot stays where it put itself: another frame changes nothing, which is what makes the
        // one frame asked for above enough.
        let (again, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        assert_eq!(buttons, plates_of(&again), "the foot does not move again");
    }

    /// The name column is **cut**, not wrapped: a route with a long name must not make its row taller than
    /// the others. `LayoutJob::simple(text, font, colour, width)` looks like it truncates and does not — it
    /// wraps (measured: a 46-character name in a 120 px column came back as four rows), so the cell uses
    /// `TextWrapping::truncate_at_width`.
    #[test]
    fn a_long_route_name_stays_in_one_row() {
        let (config, rides) = scratch("long-name");
        write_ride(
            &rides,
            "ride-long",
            "Somewhere else entirely with a very long route name that will not fit",
            "not-a-profile",
            1_700_000_000.0,
            12_400.0,
        );
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &config.data_dir().join("rides"));
        // A narrow window, so the name column really is too small for the name.
        let (shapes, _) = frame_narrow(&mut screen, &config, 700.0);

        let names: Vec<&egui::epaint::TextShape> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with("Somewhere else") => {
                    Some(text)
                }
                _ => None,
            })
            .collect();
        assert_eq!(names.len(), 1, "the row is named once");
        assert_eq!(
            names[0].galley.rows.len(),
            1,
            "the name is cut to its column, not wrapped: {names:?}"
        );
        // And the row itself did not grow: the name sits on the same line as the numbers beside it, which a
        // wrapped name (a four-row galley centred on the row) would not.
        let distance = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text().ends_with(" km") => Some(text.pos.y),
                _ => None,
            })
            .expect("the row's distance is drawn");
        assert!(
            (names[0].pos.y - distance).abs() < 0.5,
            "the name is on its row's line: {} against {distance}",
            names[0].pos.y
        );
    }

    /// One frame of the list in a drawing area of a chosen width.
    fn frame_narrow(
        screen: &mut HistoryScreen,
        config: &Config,
        width: f32,
    ) -> (Vec<egui::epaint::ClippedShape>, HistoryAction) {
        let mut action = HistoryAction::None;
        let mut output = crate::ui::style::headless_context().run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 900.0))),
                ..Default::default()
            },
            |ui| {
                action = screen.show(ui, config, false);
            },
        );
        output.textures_delta.clear();
        (output.shapes, action)
    }

    /// A row that is picked **rides that route again** — the one thing this list is uniquely good for.
    /// The newest ride is first, and it is the one on the built-in session; the one below it was ridden on
    /// a file, and a file ride is repeated from the ride's own track.
    #[test]
    fn a_picked_row_rides_that_route_again() {
        let (config, built_in) = two_rides("again");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &config.data_dir().join("rides"));
        let ctx = crate::ui::style::headless_context();

        // Nothing picked yet: `enter` on the first row, which is the newest ride.
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::ArrowUp)]);
        assert_eq!(action, HistoryAction::None, "moving is not picking");
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::Enter)]);
        assert_eq!(
            action,
            HistoryAction::Pick(Picked::Profile(built_in)),
            "the session the ride was on"
        );

        // Down to the ride on a file: what is repeated is the file it was ridden on.
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::ArrowDown)]);
        assert_eq!(action, HistoryAction::None, "moving is still not picking");
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::Enter)]);
        assert_eq!(
            action,
            HistoryAction::Pick(Picked::File {
                path: config.data_dir().join("rides/ride-file.tcx"),
                name: "Somewhere else".to_string(),
                // A ride on a file: no workout flag, no prescription — the plain case, and the one these
                // two tests are about.
                workout: false,
                prescription: None,
            })
        );

        // Escape leaves, and the ride view's list — which only reads — never picks anything.
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::Escape)]);
        assert_eq!(action, HistoryAction::Close);
        let (_, action) = frame(&ctx, &mut screen, &config, false, vec![key(Key::Enter)]);
        assert_eq!(
            action,
            HistoryAction::None,
            "inside a ride, enter is not a route"
        );
    }

    /// Reading the archive again keeps the rider's **place** in it: a delete must not throw him back to the
    /// first row (then "that one too" is a hunt through the list every time) — and the place is clamped,
    /// because the row he was on may have been the last one there is.
    #[test]
    fn reloading_keeps_the_riders_place_and_clamps_it() {
        let (config, _) = two_rides("reload-place");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &dir);
        assert_eq!(screen.rows.len(), 2);

        // A third ride arrives on disk: without keeping the place, the row under the marker becomes a
        // different ride on the next read.
        screen.selected = 1;
        write_ride(
            &dir,
            "ride-new",
            "Even newer",
            "not-a-profile",
            1_800_000_000.0,
            1_000.0,
        );
        screen.reload(&config, &dir);
        assert_eq!(screen.rows.len(), 3, "the new ride is in the list");
        assert_eq!(screen.selected, 1, "and the rider is where he was");

        // Delete down to one row: the place he had is not there any more, so it lands on the last one.
        std::fs::remove_file(dir.join("ride-new.meta.json")).unwrap();
        std::fs::remove_file(dir.join("ride-file.meta.json")).unwrap();
        screen.reload(&config, &dir);
        assert_eq!(screen.rows.len(), 1);
        assert_eq!(screen.selected, 0, "clamped to the last row there is");
    }

    /// **Deleting** is asked for, never done here: the row's own button hands the ride's own record and its
    /// own words back to the page that owns the archive, so the question can only be about the ride the
    /// rider is pointing at. Nothing else on this page deletes — not a key, not the foot — and inside a ride
    /// the list is a look-up and carries no buttons at all.
    #[test]
    fn deleting_a_row_is_asked_for_with_the_rows_own_words() {
        let (config, _) = two_rides("delete-button");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &dir);
        let ctx = crate::ui::style::headless_context();
        let units = Units::from_name(&config.ui.units);

        // Nothing asking on its own, and nothing that a key can ask for.
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![]);
        assert_eq!(
            action,
            HistoryAction::None,
            "an untouched list asks nothing"
        );
        for pressed in [Key::D, Key::U, Key::Delete] {
            let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(pressed)]);
            assert_eq!(action, HistoryAction::None, "{pressed:?} asks nothing");
        }

        // The row's own delete, pressed with the mouse: the last of the row's three squares (the manual
        // square waits for the API switch to go off).
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let squares = buttons(&shapes);
        assert_eq!(
            squares.len(),
            6,
            "two rides, three squares each: {squares:?}"
        );
        assert!(
            !texts(&shapes)
                .iter()
                .any(|text| text.galley.text() == "Delete"),
            "and the foot no longer offers it"
        );
        // The delete is found by its **mark** and not by a position: with several controls in a row the
        // index of "the one that deletes" is a second answer to which square it is ([[rustbike-pitfalls]] Nr. 68).
        let bins = glyphs(&shapes, crate::ui::icons::DELETE);
        assert_eq!(bins.len(), 2, "one bin per row");
        let action = click(
            &ctx,
            &mut screen,
            &config,
            true,
            square_of(&squares, bins[1].0).center(),
        );
        let HistoryAction::Delete { sidecar, what } = action else {
            panic!("the row's second button asks to delete: {action:?}");
        };
        assert_eq!(
            sidecar,
            dir.join("ride-file.meta.json"),
            "the row's own record, which is what names its files"
        );
        assert!(
            what.contains("Somewhere else"),
            "the row's own words: {what}"
        );
        assert!(
            what.contains(&units.format_distance(5_400.0)),
            "and how far it was: {what}"
        );
        assert_eq!(screen.rows.len(), 2, "asking deletes nothing by itself");

        // Inside a ride the same list carries neither button: `d` there is the resistance and the archive
        // is not the ride's to change.
        let (shapes, action) = frame(&ctx, &mut screen, &config, false, vec![]);
        assert!(buttons(&shapes).is_empty(), "a look-up has no buttons");
        assert_eq!(action, HistoryAction::None);
    }

    /// The **first** square of a row is the API upload, and it asks about *that* ride — while a press on the row
    /// itself still picks it, because a button in a row is not the row.
    #[test]
    fn the_upload_button_of_a_row_asks_about_that_ride() {
        let (config, _) = two_rides("upload");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &dir);
        let ctx = crate::ui::style::headless_context();
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let squares = buttons(&shapes);
        assert_eq!(squares.len(), 6, "two rides, three squares each");

        // The newest ride is the first row, and its first square is the upload.
        let action = click(&ctx, &mut screen, &config, true, squares[0].center());
        let HistoryAction::Upload {
            sidecar,
            tcx,
            name,
            what,
            handed_over,
        } = action
        else {
            panic!("the row's own button asks for the upload: {action:?}");
        };
        assert_eq!(handed_over, None, "this ride was never handed over by hand");
        assert_eq!(
            sidecar,
            dir.join("ride-flat.meta.json"),
            "the ride of the row the button belongs to"
        );
        assert_eq!(tcx, dir.join("ride-flat.tcx"), "and the file to hand over");
        assert!(
            name.starts_with("Flat"),
            "named as the row names it: {name}"
        );
        assert!(what.contains("Flat"), "and the question names it: {what}");
        assert_eq!(
            screen.rows.len(),
            2,
            "asking changes nothing in the archive"
        );

        // The row itself still picks: a button in the row is not the row.
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let at = pos2(200.0, plates(&shapes)[1].center().y);
        let action = click(&ctx, &mut screen, &config, true, at);
        assert_eq!(
            action,
            HistoryAction::None,
            "a click on the row itself picks, it does not upload"
        );
        assert_eq!(screen.selected, 1, "and it moved the marker to that row");
    }

    /// The **manual** square hands over the ride's own file — exactly the TCX the API would have sent — and it
    /// is the only way to Strava where the API upload is switched off: a ride Strava already has is not handed
    /// over a second time.
    #[test]
    fn the_manual_square_hands_over_the_rides_own_file() {
        // The manual square is the fallback for a rider without an API application, so the switch that
        // offers the API upload is off — that is where this square is shown.
        let (mut config, _) = two_rides("manual");
        config.strava.enabled = false;
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &dir);
        let ctx = crate::ui::style::headless_context();
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let squares = buttons(&shapes);
        let files = glyphs(&shapes, crate::ui::icons::UPLOAD_FILE);
        assert_eq!(files.len(), 2, "one file square per row: {files:?}");

        let action = click(
            &ctx,
            &mut screen,
            &config,
            true,
            square_of(&squares, files[0].0).center(),
        );
        let HistoryAction::HandOver { sidecar, tcx, what } = action else {
            panic!("the file square hands the ride over: {action:?}");
        };
        assert_eq!(
            sidecar,
            dir.join("ride-flat.meta.json"),
            "the hand-over also carries the sidecar, so it can be written down"
        );
        assert_eq!(
            tcx,
            dir.join("ride-flat.tcx"),
            "the ride's own file — the one the API would have sent"
        );
        assert!(what.contains("Flat"), "in the row's own words: {what}");
        assert_eq!(
            screen.rows.len(),
            2,
            "and handing it over changes nothing in the archive"
        );

        // Once Strava has the ride, the square stays where it is and asks nothing — greyed, like the upload.
        crate::history::mark_uploaded(
            &dir.join("ride-flat.meta.json"),
            Some(91_827_364),
            1_700_000_500.0,
        )
        .expect("mark it");
        screen.reload(&config, &dir);
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let squares = buttons(&shapes);
        let files = glyphs(&shapes, crate::ui::icons::UPLOAD_FILE);
        assert_eq!(files.len(), 2, "the square stays in every row");
        assert_ne!(
            files[0].1,
            crate::ui::style::GREY,
            "and it is written in the quiet tone where there is nothing left to hand over"
        );
        assert_eq!(
            files[1].1,
            crate::ui::style::GREY,
            "while the row that still has to go up wears the control's own ink"
        );
        let action = click(
            &ctx,
            &mut screen,
            &config,
            true,
            square_of(&squares, files[0].0).center(),
        );
        // A press on a square with nothing left to do asks nothing of Strava: what is left is the row's own
        // ordinary behaviour (a click in a row picks it), so the claim is about the hand-over, not about the
        // frame being silent.
        assert!(
            !matches!(
                action,
                HistoryAction::HandOver { .. } | HistoryAction::Upload { .. }
            ),
            "a ride Strava has is neither handed over nor uploaded a second time: {action:?}"
        );
    }

    /// A ride Strava already has wears the **tick**, greyed, where its upload button was — and pressing it
    /// does nothing, because a second upload of the same ride is exactly what this is all about. Its delete
    /// is unaffected.
    #[test]
    fn a_ride_that_is_already_on_strava_offers_no_upload() {
        let (config, _) = two_rides("uploaded");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &dir);
        // Strava has the newest ride.
        crate::history::mark_uploaded(
            &dir.join("ride-flat.meta.json"),
            Some(91_827_364),
            1_700_000_500.0,
        )
        .expect("mark it");
        screen.reload(&config, &dir);

        let ctx = crate::ui::style::headless_context();
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let squares = buttons(&shapes);
        // With the API upload switched on, the row carries three squares — upload, picture, delete. The
        // manual square is the fallback for a rider without an API application and appears only when that
        // switch is off.
        assert_eq!(squares.len(), 6, "three squares stand in every row");

        // The mark says which is which: the tick over the ride Strava has, the upload glyph over the other.
        let ticks = glyphs(&shapes, crate::ui::icons::OK);
        assert_eq!(ticks.len(), 1, "exactly one ride wears the tick: {ticks:?}");
        let uploads = glyphs(&shapes, crate::ui::icons::UPLOAD);
        assert_eq!(uploads.len(), 1, "and one still offers the upload");
        // Greyed: the tick is the quiet tone, not the app's button ink — and not the fault red either.
        let (_, tick_colour) = ticks[0];
        assert_ne!(
            tick_colour,
            crate::ui::style::GREY,
            "the tick is greyed out"
        );
        assert_ne!(tick_colour, crate::ui::style::FAULT);
        assert_eq!(
            uploads[0].1,
            crate::ui::style::GREY,
            "while the one that still does something wears the control's own ink"
        );

        // Pressing the greyed square asks nothing; the delete beside it still works.
        let action = click(&ctx, &mut screen, &config, true, squares[0].center());
        assert_eq!(
            action,
            HistoryAction::None,
            "a ride Strava has cannot be uploaded twice"
        );
        let bins = glyphs(&shapes, crate::ui::icons::DELETE);
        let action = click(
            &ctx,
            &mut screen,
            &config,
            true,
            square_of(&squares, bins[0].0).center(),
        );
        assert!(
            matches!(action, HistoryAction::Delete { .. }),
            "and its delete is untouched: {action:?}"
        );

        // The picture beside them is the one control that does not care what Strava knows: it is drawn from
        // the ride's own files, so it is offered for a ride Strava has just as much as for one it has not.
        let pictures = glyphs(&shapes, crate::ui::icons::PICTURE);
        assert_eq!(pictures.len(), 2, "a picture square in every row");
        let action = click(
            &ctx,
            &mut screen,
            &config,
            true,
            square_of(&squares, pictures[0].0).center(),
        );
        let HistoryAction::Picture {
            sidecar,
            what,
            activity,
        } = action
        else {
            panic!("the picture square asks for the ride's picture: {action:?}");
        };
        assert_eq!(
            activity,
            Some(91_827_364),
            "the activity Strava made of it travels with the picture: that is the page it is dragged onto"
        );
        assert_eq!(
            sidecar,
            dir.join("ride-flat.meta.json"),
            "the ride of the row it stands in"
        );
        assert!(
            what.contains("Flat"),
            "in the row's own words — the first row is the built-in session: {what}"
        );
        assert_eq!(
            pictures[0].1,
            crate::ui::style::GREY,
            "and it is written like the app's own controls, in the grey the upload wears"
        );
    }

    /// The buttons of a row are **one square each, the same size**, standing in the columns the table
    /// reserves for them — and the delete is written in the colour a fault is written in.
    #[test]
    fn the_buttons_are_the_same_size_and_one_column_each() {
        let (config, _) = two_rides("buttons");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &dir);
        let ctx = crate::ui::style::headless_context();
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let squares = buttons(&shapes);
        // The API upload is on in this config, so the row carries upload, picture and delete — the manual
        // square stands only where that switch is off.
        assert_eq!(squares.len(), 6);

        let side = squares[0].width();
        assert!(side > 12.0, "a button is a control, not a dot: {side} px");
        for square in &squares {
            assert!(
                (square.width() - side).abs() < 0.5 && (square.height() - side).abs() < 0.5,
                "every button is the same square: {square:?} against {side} px"
            );
        }
        // Per row: side by side, an upload column, the picture and then the delete, all inside the row's
        // height — the same order the rider reads them in.
        let rows = plates(&shapes);
        for (row, three) in squares.chunks(3).enumerate() {
            assert!(
                three[0].max.x < three[1].min.x && three[1].max.x < three[2].min.x,
                "upload, picture, delete — left to right: {three:?}"
            );
            let row_rect = rows[row];
            assert!(
                three
                    .iter()
                    .all(|square| row_rect.y_range().contains(square.center().y)),
                "all three stand in row {row}: {three:?} against {row_rect:?}"
            );
        }
        // The delete is red, the upload is not: the mark carries the action's colour.
        let deletes = glyphs(&shapes, crate::ui::icons::DELETE);
        assert_eq!(deletes.len(), 2, "one bin per row");
        for (_, colour) in &deletes {
            assert_eq!(
                *colour,
                crate::ui::style::FAULT,
                "the delete is the fault red"
            );
        }
        for (_, colour) in glyphs(&shapes, crate::ui::icons::UPLOAD) {
            assert_ne!(
                colour,
                crate::ui::style::FAULT,
                "the upload is not written in red"
            );
        }
        // And the columns are named, above the squares they hold.
        let headings = texts(&shapes);
        for heading in ["upload", "delete"] {
            assert!(
                headings.iter().any(|text| text.galley.text() == heading),
                "the column is labelled {heading:?}: {:?}",
                headings
                    .iter()
                    .map(|text| text.galley.text())
                    .collect::<Vec<_>>()
            );
        }
    }

    /// Mark a ride the app's own: the sidecar's own flag, set the way the recorder sets it. Read back through
    /// the real type, so a field that moved would break this rather than quietly pass.
    fn mark_simulated(sidecar: &Path) {
        let text = std::fs::read_to_string(sidecar).expect("read the sidecar");
        let mut meta: crate::record::RideMeta =
            serde_json::from_str(&text).expect("parse the sidecar");
        meta.simulated = true;
        std::fs::write(sidecar, serde_json::to_string(&meta).expect("serialise it"))
            .expect("write it back");
    }

    /// A ride the **app drove** — a headless `--simulate`, or a window ride with no hardware — never goes to
    /// Strava: its square wears the **lock** instead of the cloud, it cannot be pressed, and pressing it
    /// anyway asks nothing. Everything else about the row is untouched: the picture is still drawn from the
    /// ride's own files, and the delete is still the delete.
    ///
    /// The lock rather than a greyed cloud, because "not now" and "never" are different answers and the
    /// row already uses grey for one of them (the tick beside an uploaded ride).
    #[test]
    fn a_simulated_ride_cannot_go_to_strava() {
        // The words first, from the thing that owns them — a drawn frame cannot answer for a tooltip.
        let states = [RowStrava::Simulated];
        let buttons = RowButtons {
            states: &states,
            actions: &[RowAction::Upload, RowAction::Picture, RowAction::Delete],
            fault: crate::ui::style::FAULT,
            dim: Color32::GRAY,
        };
        assert!(
            !buttons.enabled(0, 0),
            "the upload is not a button on a ride nobody rode"
        );
        assert_eq!(
            buttons.mark(0, 0).codepoint,
            crate::ui::icons::LOCKED.codepoint,
            "it wears the lock, not the cloud"
        );
        assert_eq!(
            buttons.tip(0, 0).as_deref(),
            Some(
                "This ride was driven by the app, not ridden (--simulate, or a window without hardware) - its numbers were never ridden, so it cannot be uploaded to Strava"
            )
        );
        assert!(buttons.enabled(0, 1), "the picture is drawn either way");
        assert!(buttons.enabled(0, 2), "and a ride can always be deleted");

        // The same, with the manual square — the way up for somebody without an API application. It is the
        // second way to Strava, so it is shut for the same reason, with the same words.
        let manual = RowButtons {
            states: &states,
            actions: &[RowAction::HandOver, RowAction::Picture, RowAction::Delete],
            fault: crate::ui::style::FAULT,
            dim: Color32::GRAY,
        };
        assert!(!manual.enabled(0, 0), "the hand-over is shut as well");
        assert_eq!(
            manual.mark(0, 0).codepoint,
            crate::ui::icons::LOCKED.codepoint
        );
        assert_eq!(
            manual.tip(0, 0),
            buttons.tip(0, 0),
            "and says the same thing"
        );

        // And in a real list: one lock where the cloud would have been, and the other ride untouched.
        let (config, _) = two_rides("simulated-locked");
        let dir = config.data_dir().join("rides");
        mark_simulated(&dir.join("ride-flat.meta.json"));
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &dir);

        let ctx = crate::ui::style::headless_context();
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let locks = glyphs(&shapes, crate::ui::icons::LOCKED);
        assert_eq!(locks.len(), 1, "exactly one ride wears the lock: {locks:?}");
        assert_eq!(
            glyphs(&shapes, crate::ui::icons::UPLOAD).len(),
            1,
            "and the other row still offers the upload"
        );
        assert_eq!(
            glyphs(&shapes, crate::ui::icons::PICTURE).len(),
            2,
            "the picture is drawn for both rides"
        );
        assert_ne!(
            locks[0].1,
            crate::ui::style::FAULT,
            "the lock is not a fault: nothing went wrong, this ride just is not a ride"
        );

        // The measures behind the square agree: the newest ride (row 0, which wears the lock) asks for
        // neither way up, and the picture it does ask for is still its own.
        screen.selected = 0;
        assert!(
            screen.upload_action().is_none(),
            "a locked row must not produce an upload, whatever is pressed"
        );
        assert!(screen.hand_over_action().is_none());
        assert!(screen.picture_action().is_some());
        screen.selected = 1;
        assert!(
            screen.upload_action().is_some(),
            "and the next row is offered it as before"
        );
    }

    /// What each button says it does — as **words**, from the thing that owns them.
    ///
    /// Not from the drawn frame: a tooltip is an interaction's answer and egui opens it only for a pointer
    /// that rests, so its look belongs to the eye ([[rustbike-pitfalls]] Nr. 46). The words are a value, and
    /// they are the half a test can hold.
    #[test]
    fn each_button_says_what_it_does() {
        let states = [
            RowStrava::Open,
            RowStrava::Uploading,
            RowStrava::Uploaded(Some(1)),
            RowStrava::HandedOver,
            RowStrava::Simulated,
        ];
        let buttons = RowButtons {
            states: &states,
            actions: &[
                RowAction::Upload,
                RowAction::HandOver,
                RowAction::Picture,
                RowAction::Delete,
            ],
            fault: crate::ui::style::FAULT,
            dim: Color32::GRAY,
        };
        assert_eq!(buttons.count(), 4);
        assert_eq!(
            buttons.tip(0, 0).as_deref(),
            Some("Uploads this ride to Strava")
        );
        assert_eq!(
            buttons.tip(1, 0).as_deref(),
            Some("Uploading this ride to Strava…")
        );
        assert_eq!(
            buttons.tip(2, 0).as_deref(),
            Some("This ride is already on Strava")
        );
        // Handed over by hand: still offered, because the app cannot know whether it arrived — and it says
        // what it knows first.
        assert_eq!(
            buttons.tip(3, 0).as_deref(),
            Some(
                "Uploads this ride to Strava - its file was already taken to the upload page by hand, so only do this if it did not arrive"
            )
        );
        // The **manual** hand-off beside it: the same terms, and it says what it does instead of what it
        // sends — because it sends nothing.
        for (row, state) in states.iter().enumerate() {
            let hand = match state {
                RowStrava::Open => {
                    "Shows this ride's file in the file manager and opens Strava's upload page - pick it there with Choose files, nothing is sent from here"
                }
                RowStrava::Uploading => "Uploading this ride to Strava…",
                RowStrava::Uploaded(_) => "This ride is already on Strava",
                RowStrava::HandedOver => {
                    "This ride's file was already taken to Strava's upload page by hand - this app cannot tell whether it arrived"
                }
                // The lock, on this square as on the cloud: the same sentence, because the reason is the
                // ride's own origin and not the square that was pressed.
                RowStrava::Simulated => {
                    "This ride was driven by the app, not ridden (--simulate, or a window without hardware) - its numbers were never ridden, so it cannot be uploaded to Strava"
                }
            };
            assert_eq!(
                buttons.tip(row, 1).as_deref(),
                Some(hand),
                "the manual hand-off says what it does, in every row"
            );
            assert_eq!(
                buttons.enabled(row, 1),
                *state == RowStrava::Open,
                "and it is offered exactly while the ride still has to go up"
            );
            let picture = match state {
                // A ride Strava knows is opened on Strava as well — the page its picture is dragged onto.
                RowStrava::Uploaded(Some(_)) => {
                    "Draws this ride's picture, shows it in the file manager and opens the activity on Strava - drag it onto the Media box"
                }
                _ => {
                    "Draws this ride's picture and shows it in the file manager - drag it onto the activity on Strava"
                }
            };
            assert_eq!(
                buttons.tip(row, 2).as_deref(),
                Some(picture),
                "the picture says what it draws and where it goes, in every row"
            );
            assert!(
                buttons.enabled(row, 2),
                "and it can be pressed whatever Strava knows about the ride"
            );
            assert_eq!(
                buttons.tip(row, 3).as_deref(),
                Some("Deletes this ride: its ride file, its record and its journal"),
                "the delete says what goes, in every row"
            );
            assert!(buttons.enabled(row, 3), "and it can always be pressed");
        }
        assert!(
            buttons.enabled(0, 0),
            "a ride Strava has not seen can go up"
        );
        assert!(!buttons.enabled(1, 0), "one on its way already cannot");
        assert!(
            !buttons.enabled(2, 0),
            "and one Strava has certainly cannot"
        );
        assert!(
            buttons.enabled(3, 0),
            "but a ride handed over by hand can still be uploaded properly - the app cannot know whether it arrived"
        );

        // A table without the API upload — `[strava] enabled = false` — keeps the three squares that need no
        // application, and the manual hand-off is the first of them.
        let without_api = RowButtons {
            states: &states,
            actions: &[RowAction::HandOver, RowAction::Picture, RowAction::Delete],
            fault: crate::ui::style::FAULT,
            dim: Color32::GRAY,
        };
        assert_eq!(without_api.count(), 3);
        assert_eq!(
            without_api.mark(0, 0).codepoint,
            crate::ui::icons::UPLOAD_FILE.codepoint,
            "with the upload switched off, the manual hand-off comes first"
        );
        assert_eq!(
            without_api.mark(0, 1).codepoint,
            crate::ui::icons::PICTURE.codepoint,
            "then the picture"
        );
        assert_eq!(
            without_api.mark(0, 2).codepoint,
            crate::ui::icons::DELETE.codepoint,
            "and the bin is still the last thing in the row"
        );
    }

    /// The buttons' room is **reserved** in the row and not taken from it: with the API upload switched off
    /// the rows stand exactly where they stood, that one column is gone, and the three squares that need no
    /// application — the manual hand-off, the picture and the bin — are still there.
    #[test]
    fn the_buttons_do_not_move_the_rows() {
        let (mut config, _) = two_rides("room");
        let dir = config.data_dir().join("rides");
        let ctx = crate::ui::style::headless_context();

        let mut offered = HistoryScreen::new();
        loaded(&mut offered, &config, &dir);
        let (shapes, _) = frame(&ctx, &mut offered, &config, true, vec![]);
        // With the API upload on, the row carries upload, picture and delete — the manual square is the
        // fallback and stands only where that switch is off.
        for heading in ["upload", "picture", "delete"] {
            assert!(
                texts(&shapes)
                    .iter()
                    .any(|text| text.galley.text() == heading),
                "the {heading} column is there"
            );
        }
        assert!(
            !texts(&shapes)
                .iter()
                .any(|text| text.galley.text() == "manual"),
            "the manual column waits for the API switch to go off"
        );
        assert_eq!(buttons(&shapes).len(), 6);
        let with = plates(&shapes);

        config.strava.enabled = false;
        let mut bare = HistoryScreen::new();
        loaded(&mut bare, &config, &dir);
        let (shapes, _) = frame(&ctx, &mut bare, &config, true, vec![]);
        assert!(
            !texts(&shapes)
                .iter()
                .any(|text| text.galley.text() == "upload"),
            "switched off, the upload column is gone"
        );
        for heading in ["manual", "picture", "delete"] {
            assert!(
                texts(&shapes)
                    .iter()
                    .any(|text| text.galley.text() == heading),
                "but the {heading} column stays — it needs no API: a file, a picture, a bin"
            );
        }
        assert_eq!(
            buttons(&shapes).len(),
            6,
            "and the three squares that need no application are still there"
        );
        let without = plates(&shapes);

        assert_eq!(with.len(), without.len(), "the same rides are drawn");
        for (offered, bare) in with.iter().zip(&without) {
            assert_eq!(
                offered.y_range(),
                bare.y_range(),
                "the row stands where it stood"
            );
            assert_eq!(offered.height(), bare.height(), "at the same height");
        }
    }

    /// The mouse: the row under the pointer is drawn as the row under the pointer, a click picks it, and a
    /// second click rides it. Without that answer to the pointer the table can only be read with a
    /// keyboard, which is not what a rider looking at a list of rides expects.
    #[test]
    fn the_mouse_picks_a_row_and_a_second_click_rides_it() {
        let (config, built_in) = two_rides("mouse");
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &config.data_dir().join("rides"));
        let ctx = crate::ui::style::headless_context();
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let rows = plates(&shapes);
        let second = rows[1].center().y;
        let at = pos2(200.0, second);

        // Over the second row: it is drawn as hovered, and that is all.
        let (shapes, action) = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerMoved(at)],
        );
        let hovered = shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Rect(rect) => {
                rect.rect.y_range().contains(second) && rect.rect.width() > 100.0
            }
            _ => false,
        });
        assert!(hovered, "the row under the pointer is drawn as such");
        assert_eq!(action, HistoryAction::None, "hovering is not picking");
        assert_eq!(screen.selected, 0, "and it does not move the pick either");

        // Pressed and released on it: picked, and the same again rides it.
        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![
                Event::PointerMoved(at),
                Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::default(),
                },
            ],
        );
        let (_, action) = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }],
        );
        assert_eq!(
            action,
            HistoryAction::None,
            "one click picks, it does not ride"
        );
        assert_eq!(screen.selected, 1, "the click picked the row under it");

        // A second click on the row that is picked rides it.
        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerMoved(at)],
        );
        let click = |pressed| {
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            }]
        };
        let _ = frame(&ctx, &mut screen, &config, true, click(true));
        let (_, action) = frame(&ctx, &mut screen, &config, true, click(false));
        assert_eq!(
            action,
            HistoryAction::Pick(Picked::File {
                path: config.data_dir().join("rides/ride-file.tcx"),
                name: "Somewhere else".to_string(),
                // A ride on a file: no workout flag, no prescription — the plain case, and the one these
                // two tests are about.
                workout: false,
                prescription: None,
            }),
            "the second click on a picked row rides it"
        );
        let _ = built_in;
    }

    /// A ride that is **no** workout keeps the ordinary ink, and its tip says nothing: only a workout has
    /// something to say about itself that the row cannot show.
    #[test]
    fn a_route_ride_has_no_colour_or_tip_of_its_own() {
        let (config, rides) = scratch("plain-mark");
        write_ride(
            &rides,
            "ride-100",
            "Flat 20 km",
            "session-id",
            100.0,
            1_000.0,
        );
        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &rides);
        use crate::ui::table::Rows;
        let rows = &screen.rows;
        let route = rows
            .iter()
            .position(|row| row.cells[ROUTE_COLUMN] == "Flat 20 km")
            .expect("the route is a row");
        assert!(
            !rows
                .coloured_cells(route)
                .iter()
                .any(|(column, _)| *column == ROUTE_COLUMN),
            "a route ride's name keeps the ordinary ink: {:?}",
            rows.coloured_cells(route)
        );
        assert_eq!(rows.hint(route), None, "and it has nothing to explain");
    }

    /// A workout ride's name is **not** written in a colour of its own. The amber was tried and taken back
    /// out: the picked row is the amber plate, so an amber name on it is yellow on yellow. What tells a workout
    /// apart is its picture — and, where there is no picture to draw (a ride recorded before the app kept the
    /// prescription), the row's own tip.
    #[test]
    fn a_workout_ride_has_no_name_colour_but_says_what_it_is() {
        let (config, rides) = scratch("workout-mark");
        write_ride(
            &rides,
            "ride-100",
            "Flat 20 km",
            "session-id",
            100.0,
            1_000.0,
        );
        let marked = |stem: &str, at: f64, name: &str, prescription: bool| {
            let mut meta = RideMeta::new(
                "workout-id".into(),
                Some(name.into()),
                at,
                1.0,
                true,
                10_000.0,
                100.0,
            );
            meta.distance_m = 10_000.0;
            meta.workout = true;
            if prescription {
                meta.prescription = Some(
                    crate::erg::parse(
                        "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
                         0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
                        None,
                        None,
                    )
                    .expect("the workout parses"),
                );
            }
            std::fs::write(
                rides.join(format!("{stem}.meta.json")),
                serde_json::to_string(&meta).expect("serialise"),
            )
            .expect("write the sidecar");
        };
        marked("ride-200", 200.0, "4 X 4 MIN INTERVALS", true);
        marked("ride-300", 300.0, "OLD INTERVALS", false);

        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &rides);
        use crate::ui::table::Rows;
        let rows = &screen.rows;
        let at = |name: &str| {
            rows.iter()
                .position(|row| row.cells[ROUTE_COLUMN] == name)
                .unwrap_or_else(|| panic!("{name} is a row"))
        };
        for name in ["4 X 4 MIN INTERVALS", "OLD INTERVALS"] {
            assert!(
                !rows
                    .coloured_cells(at(name))
                    .iter()
                    .any(|(column, _)| *column == ROUTE_COLUMN),
                "{name} wears no colour of its own: {:?}",
                rows.coloured_cells(at(name))
            );
        }
        assert_eq!(
            rows.hint(at("4 X 4 MIN INTERVALS")),
            None,
            "a workout with its picture on the row has nothing left to explain"
        );
        let said = rows
            .hint(at("OLD INTERVALS"))
            .expect("a workout with no picture says what it is");
        assert!(said.contains("workout"), "{said}");
    }

    /// A workout ride's row is pictured by **its own prescription** — the marks the sidecar kept, drawn by the
    /// same job that draws the strip under the ride — and a route ride's row by its gradients, on the one shared
    /// table. A ride that carries the flag but no prescription (recorded before the app kept one) is still a
    /// workout and says so in its tip; it has no picture to draw.
    #[test]
    fn a_workout_ride_row_is_pictured_by_its_prescription() {
        use crate::ui::table::{Rows, Thumb};
        let (config, rides) = scratch("workout-thumb");
        write_ride(
            &rides,
            "ride-100",
            "Flat 20 km",
            "session-id",
            100.0,
            1_000.0,
        );
        let workout = crate::erg::parse(
            "[COURSE HEADER]\nDESCRIPTION = INTERVALS\nMINUTES WATTS\n[END COURSE HEADER]\n\
             [COURSE DATA]\n0.0 150\n2.0 150\n2.0 300\n4.0 300\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("the workout parses");
        let mut meta = RideMeta::new(
            "workout-id".into(),
            Some("4 X 4 MIN INTERVALS".into()),
            200.0,
            1.0,
            true,
            10_000.0,
            100.0,
        );
        meta.distance_m = 10_000.0;
        meta.workout = true;
        meta.prescription = Some(workout.clone());
        std::fs::write(
            rides.join("ride-200.meta.json"),
            serde_json::to_string(&meta).expect("serialise"),
        )
        .expect("write the sidecar");
        // …and an older one: the flag, no marks. The app has to read it as a workout with nothing to draw,
        // not as a fault and not as a route.
        let mut old = RideMeta::new(
            "workout-id".into(),
            Some("OLD INTERVALS".into()),
            300.0,
            1.0,
            true,
            10_000.0,
            100.0,
        );
        old.workout = true;
        std::fs::write(
            rides.join("ride-300.meta.json"),
            serde_json::to_string(&old).expect("serialise"),
        )
        .expect("write the sidecar");

        let mut screen = HistoryScreen::new();
        loaded(&mut screen, &config, &rides);
        let rows = &screen.rows;
        let at = |name: &str| {
            rows.iter()
                .position(|row| row.cells[ROUTE_COLUMN] == name)
                .unwrap_or_else(|| panic!("{name} is a row"))
        };
        assert!(
            matches!(rows.thumb(at("4 X 4 MIN INTERVALS")), Thumb::Workout(kept)
                if kept.marks == workout.marks),
            "the workout ride is pictured by the prescription its own sidecar kept"
        );
        assert!(
            matches!(rows.thumb(at("Flat 20 km")), Thumb::Grades(_)),
            "a route ride is pictured by its gradients"
        );
        assert!(
            matches!(rows.thumb(at("OLD INTERVALS")), Thumb::Grades(grades) if grades.is_empty()),
            "a workout from before the prescription was kept has no picture — and is not a fault"
        );
        assert!(
            rows.hint(at("OLD INTERVALS"))
                .is_some_and(|said| said.contains("workout")),
            "…and it still says what it was, in the row's tip rather than in a colour"
        );
        // What picking the row **takes over**: the prescription the ride's own files kept, or `None` for the
        // ride recorded before the app kept one.
        match &rows[at("4 X 4 MIN INTERVALS")].picked {
            Picked::File {
                workout: was_workout,
                prescription,
                ..
            } => {
                assert!(*was_workout, "the ride says it was a workout");
                assert_eq!(
                    prescription.as_ref().map(|kept| kept.marks.clone()),
                    Some(workout.marks.clone()),
                    "and it brings the prescription it was ridden to"
                );
            }
            other => panic!("a ride on a file is picked as its file: {other:?}"),
        }
        match &rows[at("OLD INTERVALS")].picked {
            Picked::File {
                workout: was_workout,
                prescription,
                ..
            } => {
                assert!(*was_workout, "the flag is there");
                assert!(prescription.is_none(), "the prescription is not");
            }
            other => panic!("a ride on a file is picked as its file: {other:?}"),
        }

        // Drawn: the prescription is a filled shape on the frame, where a gradient picture is a line.
        let (shapes, _) = frame(
            &crate::ui::style::headless_context(),
            &mut screen,
            &config,
            true,
            Vec::new(),
        );
        assert!(
            shapes
                .iter()
                .any(|clipped| matches!(clipped.shape, egui::Shape::Mesh(_))),
            "the workout's prescription is filled in its row"
        );
    }
}
