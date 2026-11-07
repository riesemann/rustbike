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
use crate::ui::table::{self, Column};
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
    File {
        path: PathBuf,
        name: String,
    },
    Profile(&'static TrainingProfile),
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
    /// The route's gradients over its distance, one per column of the picture — empty where there is no
    /// shape to draw: a file that has gone, or one that cannot be read back.
    picture: Vec<f64>,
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

/// The column the standing is written in — the one cell that carries a colour of its own.
const GAP_COLUMN: usize = 8;
/// The colours the standing is written in: gold for the best ride on that route, green for one that beat
/// it, orange for one that did not.
const BEST_COLOUR: Color32 = Color32::from_rgb(240, 205, 70);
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
    /// The built-in sessions, by the route id their shape produces: how a ride is recognised as having
    /// been on one of them.
    profile_ids: Vec<(String, &'static TrainingProfile)>,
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
    pub fn load(&mut self, config: &Config, dir: &Path) {
        // The directory is not kept: it used to be said at the foot of the list, and that line is gone — a
        // field nobody reads is a second answer to a question the page no longer asks.
        self.selected = 0;
        self.widths.clear();
        self.foot_height = 0.0;
        self.failed = None;
        self.unreadable.clear();
        // What the page had to say was about the archive as it *was*; the read is the newer truth.
        self.status = None;
        self.profile_ids = crate::training::profiles_by_route_id(&config.profile);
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
                picture,
                picked: self.picked_from(ride, name.clone()),
                sidecar: ride.sidecar.clone(),
                tcx: ride.tcx.clone(),
                name,
                strava: ride.meta.strava.clone(),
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
        self.load(config, dir);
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
    /// row is not a button, and a key that acted anyway would upload what the list says is uploaded.
    fn upload_action(&self) -> Option<HistoryAction> {
        let row = self.rows.get(self.selected)?;
        let state = self.state_of(row);
        if state != RowStrava::Open {
            return None;
        }
        Some(HistoryAction::Upload {
            sidecar: row.sidecar.clone(),
            tcx: row.tcx.clone(),
            name: row.name.clone(),
            what: row.describe(),
        })
    }

    /// What a row says about Strava.
    fn state_of(&self, row: &Row) -> RowStrava {
        if row.uploading {
            return RowStrava::Uploading;
        }
        match &row.strava {
            Some(upload) => RowStrava::Uploaded(upload.activity_id),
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
            return Picked::Profile(profile);
        }
        // The ride's own track is the route that was ridden, so it is rideable as long as the file is
        // there at all — and the file is what the list was just read from.
        Picked::File {
            path: ride.tcx.clone(),
            name,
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
            let mut delete = false;
            let mut upload = false;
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
                if input.key_pressed(egui::Key::D) {
                    delete = true;
                }
                if input.key_pressed(egui::Key::U) {
                    upload = true;
                }
            });
            // The same question the row's own control asks, for the row the marker is on — the list has two
            // ways to be driven, and both name the row the rider is looking at.
            if upload && let Some(asked) = self.upload_action() {
                action = asked;
            }
            if delete && !self.rows.is_empty() {
                action = self.delete_action();
            }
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
        let (pick, delete, back) =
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
                let mut delete = false;
                let mut back = false;
                ui.horizontal(|ui| {
                    if pickable {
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
                        // The other thing a row is for: **deleting it**. The outlined control and not the
                        // amber plate — the amber one is the page's own action, and a delete is a question
                        // before it is an action (the box is the page's, [`HistoryAction::Delete`]).
                        delete = crate::ui::style::shortcut(
                            crate::ui::style::button_enabled_with_icon(
                                ui,
                                !self.rows.is_empty(),
                                crate::ui::style::Variant::Secondary,
                                crate::ui::icons::DELETE,
                                "Delete",
                                crate::ui::style::CONTROL_PT * scale,
                            ),
                            "d",
                            scale,
                        )
                        .clicked();
                    }
                    // The way back with the mouse, and the same key the page answers to: `esc` on the start
                    // screen, `h` inside a ride. The shared helper, so it is the same button on every page of
                    // the app — and at the **right** end of the foot on every page too: what a page itself does
                    // stays where the eye starts reading.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        back = crate::ui::style::back_button(
                            ui,
                            if pickable { "esc" } else { "h" },
                            scale,
                        );
                    });
                });
                // And that is all: the keys line and the path line under the buttons are gone from this page too
                // („kann Raus - ist nicht immer wahr und jetzt unnötig"). What the keys do is the two buttons
                // right here and the table above; where the rides live is not a question this page is opened
                // for. A **fault** above the buttons stays — that one is the page's own state, not a hint.
                (pick, delete, back)
            });

        // The table itself: the heading row, the rows, and what the pointer did to them — one drawing for
        // every list in the app, so the ride list and the route pickers cannot drift apart.
        // What every row says about Strava, worked out once for the frame: the control is drawn from this
        // and the table reserves its width from it, so the two can never disagree about which row is which.
        let uploads: Vec<RowStrava> = self.rows.iter().map(|row| self.state_of(row)).collect();
        let controls = UploadControl {
            states: &uploads,
            // The archive is the start screen's to change: the list inside a ride reads it.
            offered: pickable && config.strava.enabled,
        };
        let outcome = table::show(
            ui,
            &COLUMNS,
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
        // A press on a row's own control asks about **that** row — and only that row is selected with it,
        // because the question has to name what the rider pressed.
        if let Some(index) = outcome.control {
            self.selected = index;
            if pickable && let Some(asked) = self.upload_action() {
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
            // The upload the key or the control already asked for stands: a press on a row's button is not
            // a press on the row, and nothing below may turn it into a pick.
        } else if delete && !self.rows.is_empty() {
            action = self.delete_action();
        } else if (entered || pick) && !self.rows.is_empty() {
            action = HistoryAction::Pick(self.rows[self.selected].picked.clone());
        }
        action
    }
}

/// The control at the right end of every row: the ride's **own** upload.
///
/// It is not a widget but a painted line, because the row it stands in is one allocated rect with a click
/// sense ([`crate::ui::table::RowControls`]); what its states mean is the list's, and what they look like
/// follows the app's controls — a [`crate::ui::style::Variant::Secondary`] plate while there is something
/// to press, and quiet grey words once Strava has the ride, because there is nothing left to do to it.
struct UploadControl<'a> {
    /// What every row says about Strava, in the order of the table's rows.
    states: &'a [RowStrava],
    /// Whether the list may offer the upload at all: only the page that owns the archive does, and only
    /// while `[strava] enabled` is on.
    offered: bool,
}

impl UploadControl<'_> {
    fn label(state: &RowStrava) -> &'static str {
        match state {
            RowStrava::Open => "Upload",
            RowStrava::Uploading => "Uploading",
            RowStrava::Uploaded(_) => "Uploaded",
        }
    }

    fn mark(state: &RowStrava) -> egui_material_icons::MaterialIcon {
        match state {
            RowStrava::Open | RowStrava::Uploading => crate::ui::icons::UPLOAD,
            RowStrava::Uploaded(_) => crate::ui::icons::OK,
        }
    }

    /// The three states, so the widest of them is what every row reserves: a column that changed width the
    /// moment an upload finished would move every other column of the table with it.
    fn every_state() -> [RowStrava; 3] {
        [
            RowStrava::Open,
            RowStrava::Uploading,
            RowStrava::Uploaded(None),
        ]
    }

    fn measured(ui: &Ui, state: &RowStrava, size: f32) -> f32 {
        crate::ui::style::control_content_width(ui, Self::mark(state), Self::label(state), size)
            + 2.0 * (CONTROL_PAD_OF_TEXT * size)
    }
}

/// The air a row's control keeps inside its own plate, as a share of the text's size — the padding of the
/// app's own buttons, in the same proportion.
const CONTROL_PAD_OF_TEXT: f32 = 0.62;

impl crate::ui::table::RowControls for UploadControl<'_> {
    fn width(&self, ui: &Ui, scale: f32) -> f32 {
        if !self.offered {
            return 0.0;
        }
        Self::every_state()
            .iter()
            .map(|state| Self::measured(ui, state, ROW_PT * scale))
            .fold(0.0, f32::max)
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        rect: egui::Rect,
        row: usize,
        hovered: bool,
        scale: f32,
    ) {
        let Some(state) = self.states.get(row) else {
            return;
        };
        let size = ROW_PT * scale;
        let colour = crate::ui::style::GREY;
        // The plate is what "you can press this" looks like, and only the state that offers something
        // wears it: an upload in flight and a ride already on Strava are states, not buttons.
        if *state == RowStrava::Open || *state == RowStrava::Uploading {
            crate::ui::style::control_plate(painter, rect, hovered && *state == RowStrava::Open);
        }
        crate::ui::style::control_content(
            painter,
            rect,
            Self::mark(state),
            Self::label(state),
            size,
            colour,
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
    fn picture(&self, row: usize) -> &[f64] {
        &self[row].picture
    }
    fn coloured_cell(&self, row: usize) -> Option<(usize, Color32)> {
        self[row].gap_colour.map(|colour| (GAP_COLUMN, colour))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{RideMeta, RideSummary};
    use crate::ui::profile::PREVIEW;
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

    /// The archive of two rides, one on a built-in session and one on a file — both ways of finding a
    /// route back are then in the list. Returns the config and the session the first ride was on.
    fn two_rides(name: &str) -> (Config, &'static TrainingProfile) {
        let (config, rides) = scratch(name);
        let built_in = crate::training::PROFILES
            .iter()
            .find(|profile| profile.name.starts_with("Flat"))
            .expect("the flat session");
        let id = crate::training::profiles_by_route_id(&config.profile)
            .into_iter()
            .find(|(_, profile)| profile.name.starts_with("Flat"))
            .map(|(id, _)| id)
            .expect("its route id");
        write_ride(
            &rides,
            "ride-flat",
            built_in.name,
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
        (config, built_in)
    }

    /// The count and the total are a **caption for the table**: small, at the right end, and close above the
    /// line the table starts under — and not a second heading beside the title, where it stood and where it took
    /// the width the table's own right-aligned numbers are read against.
    #[test]
    fn the_count_and_the_total_are_a_right_aligned_caption_above_the_table() {
        let (config, _) = two_rides("caption");
        let mut screen = HistoryScreen::new();
        screen.load(&config, &config.data_dir().join("rides"));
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
        screen.load(&config, &config.data_dir().join("rides"));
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
        screen.load(&config, &config.data_dir().join("rides"));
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
        screen.load(&empty, &empty.data_dir().join("rides"));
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
        screen.load(&config, &config.data_dir().join("rides"));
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
            ["Choose", "Delete", "Back"]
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
        screen.load(&config, &config.data_dir().join("rides"));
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
        screen.load(&config, &config.data_dir().join("rides"));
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
        screen.load(&config, &dir);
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

    /// **Deleting** is asked for, never done here: `d` — and the button beside *Choose* — hand the row's own
    /// record and its own words back to the page that owns the archive, so the question can only be about
    /// the ride the rider is pointing at. Inside a ride the same key is the resistance, and that list is a
    /// look-up: nothing is asked for there.
    #[test]
    fn deleting_a_row_is_asked_for_with_the_rows_own_words() {
        let (config, _) = two_rides("delete-key");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        screen.load(&config, &dir);
        let ctx = crate::ui::style::headless_context();
        let units = Units::from_name(&config.ui.units);
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![]);
        assert_eq!(
            action,
            HistoryAction::None,
            "an untouched list asks nothing"
        );

        // The marker walks with the arrows, and the question is about the row he walked to.
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::ArrowDown)]);
        assert_eq!(action, HistoryAction::None, "walking is not asking");
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::D)]);
        let HistoryAction::Delete { sidecar, what } = action else {
            panic!("d asks about the row under the marker: {action:?}");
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

        // The mouse asks the same thing — a row that answers the pointer everywhere else has to here.
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let at = texts(&shapes)
            .iter()
            .find(|text| text.galley.text() == "Delete")
            .map(|text| text.pos + vec2(4.0, 4.0))
            .expect("the Delete button is drawn");
        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerMoved(at)],
        );
        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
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
        assert!(
            matches!(action, HistoryAction::Delete { .. }),
            "the button asks too: {action:?}"
        );

        // Inside a ride, `d` is the resistance and this page is a look-up.
        let (_, action) = frame(&ctx, &mut screen, &config, false, vec![key(Key::D)]);
        assert_eq!(
            action,
            HistoryAction::None,
            "the ride view's list only reads"
        );
    }

    /// The button at the end of a row asks about **that** ride, and a press on it is not a press on the
    /// row: the row's own click would pick the route, and the rider pressed something else entirely.
    #[test]
    fn the_button_at_the_end_of_a_row_asks_about_that_ride() {
        let (config, _) = two_rides("upload");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        screen.load(&config, &dir);
        let ctx = crate::ui::style::headless_context();
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let buttons: Vec<egui::epaint::TextShape> = texts(&shapes)
            .into_iter()
            .filter(|text| text.galley.text() == "Upload")
            .collect();
        assert_eq!(buttons.len(), 2, "every row offers its own upload");
        // The newest ride is the first row, and its button is the one pressed.
        let at = buttons[0].pos + vec2(4.0, 4.0);

        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerMoved(at)],
        );
        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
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
        let HistoryAction::Upload {
            sidecar,
            tcx,
            name,
            what,
        } = action
        else {
            panic!("the row's own button asks for the upload: {action:?}");
        };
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

        // The row itself still picks: the button is the right end of the row, not the row.
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let row = plates(&shapes)[1].center().y;
        let at = pos2(200.0, row);
        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerMoved(at)],
        );
        let _ = frame(
            &ctx,
            &mut screen,
            &config,
            true,
            vec![Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            }],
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
            "a click on the row itself picks, it does not upload"
        );
        assert_eq!(screen.selected, 1, "and it moved the marker to that row");
    }

    /// A ride Strava already has offers **nothing to press** — and the key that asks is quiet about it too,
    /// because a second upload of the same ride is what this is all about.
    #[test]
    fn a_ride_that_is_already_on_strava_offers_no_button() {
        let (config, _) = two_rides("uploaded");
        let dir = config.data_dir().join("rides");
        let mut screen = HistoryScreen::new();
        screen.load(&config, &dir);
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
        let all = texts(&shapes);
        assert_eq!(
            all.iter()
                .filter(|text| text.galley.text() == "Upload")
                .count(),
            1,
            "only the ride Strava does not have is offered"
        );
        assert!(
            all.iter().any(|text| text.galley.text() == "Uploaded"),
            "and the other says what it is: {:?}",
            all.iter()
                .map(|text| text.galley.text())
                .collect::<Vec<_>>()
        );

        // `u` asks nothing about it: the marker starts on the newest row, which is the uploaded one.
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::U)]);
        assert_eq!(
            action,
            HistoryAction::None,
            "the key does not upload what the list says is uploaded"
        );

        // On the row that is not on Strava it asks, and names that ride.
        let (_, _) = frame(&ctx, &mut screen, &config, true, vec![key(Key::ArrowDown)]);
        let (_, action) = frame(&ctx, &mut screen, &config, true, vec![key(Key::U)]);
        let HistoryAction::Upload { sidecar, .. } = action else {
            panic!("the key asks about the row under the marker: {action:?}");
        };
        assert_eq!(sidecar, dir.join("ride-file.meta.json"));
    }

    /// The button's room is **reserved** in the row and not taken from it: with the offer switched off the
    /// rows stand exactly where they stood, and no button is drawn. A button that pushed the columns around
    /// would move the table every time one row changed state.
    #[test]
    fn the_button_does_not_move_the_rows() {
        let (mut config, _) = two_rides("room");
        let dir = config.data_dir().join("rides");
        let ctx = crate::ui::style::headless_context();

        let mut offered = HistoryScreen::new();
        offered.load(&config, &dir);
        let (shapes, _) = frame(&ctx, &mut offered, &config, true, vec![]);
        assert!(
            texts(&shapes)
                .iter()
                .any(|text| text.galley.text() == "Upload"),
            "the offer is there"
        );
        let with = plates(&shapes);

        config.strava.enabled = false;
        let mut bare = HistoryScreen::new();
        bare.load(&config, &dir);
        let (shapes, _) = frame(&ctx, &mut bare, &config, true, vec![]);
        assert!(
            !texts(&shapes)
                .iter()
                .any(|text| text.galley.text() == "Upload"),
            "switched off, nothing is offered"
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
        screen.load(&config, &config.data_dir().join("rides"));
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
            }),
            "the second click on a picked row rides it"
        );
        let _ = built_in;
    }
}
