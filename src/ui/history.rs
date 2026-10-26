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

use egui::{Color32, FontId, Rect, Ui};

use crate::compare::{self, RouteReference};
use crate::config::Config;
use crate::history::{History, RideEntry};
use crate::training::TrainingProfile;
use crate::ui::profile::PREVIEW;
use crate::ui::style::{BODY_PT, ROW_PT, TITLE_PT};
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
}

/// The table's columns, in the order they are drawn: the heading, and whether the values in the column are
/// read **right-aligned**. The numbers are, so that a column can be compared down its length; when and
/// where are read as words.
const COLUMNS: [(&str, bool); 9] = [
    ("when", false),
    ("route", false),
    ("distance", true),
    ("time", true),
    ("avg W", true),
    ("max W", true),
    ("bpm", true),
    ("up", true),
    ("gap", true),
];

/// The column that takes what the other columns leave. A row is looked up by name, but a name can be cut
/// short and a number cannot, so the name is the one column that gives way.
const NAME_COLUMN: usize = 1;
/// The column the standing is written in — the one cell that carries a colour of its own.
const GAP_COLUMN: usize = 8;
/// The colours the standing is written in: gold for the best ride on that route, green for one that beat
/// it, orange for one that did not.
const BEST_COLOUR: Color32 = Color32::from_rgb(240, 205, 70);
const AHEAD_COLOUR: Color32 = Color32::from_rgb(120, 230, 140);
const BEHIND_COLOUR: Color32 = Color32::from_rgb(235, 140, 70);
/// The air above and below a row's content, and the strip the floating scroll bar is given instead of
/// taking it off the last column.
const ROW_PAD_Y: f32 = 3.0;
pub const SCROLLBAR_ROOM: f32 = 12.0;
/// The air between two columns, between the picture and the name, and between two rows.
const COLUMN_GAP: f32 = 10.0;
const PICTURE_GAP: f32 = 9.0;
const ROW_SPACE: f32 = 5.0;
/// How much of the name column has to be left before the picture is worth keeping — in characters of the
/// row's own text, because that is what is being traded away.
const MIN_NAME_CHARS: f32 = 10.0;

/// The ride list's own state: what it read, what it drew with last time, and which row is picked.
pub struct HistoryScreen {
    /// The archive as it was read: newest first, and what could not be read.
    rides: Vec<RideEntry>,
    unreadable: Vec<String>,
    /// Why the ride directory could not be read at all, where it could not.
    failed: Option<String>,
    /// The directory the sidecars (and the pictures) come from, said at the foot of the list.
    dir: PathBuf,
    /// The rows, formatted when the list was loaded.
    rows: Vec<Row>,
    /// How wide every column but the name has to be, measured from the rows when the list is first laid
    /// out. Empty until then.
    fixed: Vec<f32>,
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
            dir: PathBuf::new(),
            rows: Vec::new(),
            fixed: Vec::new(),
            profile_ids: Vec::new(),
            pictures: HashMap::new(),
            bests: HashMap::new(),
            selected: 0,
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
        self.dir = dir.to_path_buf();
        self.selected = 0;
        self.fixed.clear();
        self.foot_height = 0.0;
        self.failed = None;
        self.unreadable.clear();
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
                picked: self.picked_from(ride, name),
            });
        }
        self.rows = rows;
        self.rides = rides;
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
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("History")
                    .size(TITLE_PT * scale)
                    .strong(),
            );
            ui.label(
                egui::RichText::new(format!(
                    "{} rides - {} in total",
                    self.rides.len(),
                    units.format_distance(self.rides.iter().map(|ride| ride.meta.distance_m).sum())
                ))
                .size(BODY_PT * scale)
                .weak(),
            );
        });
        ui.add_space(crate::ui::style::TITLE_GAP_PT * scale);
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
        let (pick, back) =
            crate::ui::style::foot_panel(ui, "history-foot", &mut self.foot_height, |ui| {
                // A ride that cannot be read is named, not hidden: the file is on disk, so a rider who
                // sees the count and not the ride would ask.
                // A fault, and a ride that cannot be read, are status lines like everything else in a
                // foot: same size, same corner — the colour is what makes them a fault.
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
                ui.add_space(6.0);
                let mut pick = false;
                let mut back = false;
                ui.horizontal(|ui| {
                    if pickable {
                        // "Choose", like a picker's button and not "Ride it again": picking a row names
                        // the route the rider is about to ride, and the ride itself is started on the
                        // home screen (which asks first).
                        pick = crate::ui::style::action_button(
                            ui,
                            !self.rows.is_empty(),
                            "Choose (Enter)",
                            scale,
                        );
                    }
                    // The way back with the mouse, and the same key the page answers to: `esc` on the
                    // start screen, `h` inside a ride. The shared helper, so it is the same button on
                    // every page of the app.
                    back = crate::ui::style::back_button(
                        ui,
                        if pickable { "esc" } else { "h" },
                        scale,
                    );
                });
                ui.add_space(4.0);
                crate::ui::style::status_line(
                    ui,
                    &if pickable {
                        format!(
                            "up/down read the rows, enter takes the route - the files live in {}",
                            self.dir.display()
                        )
                    } else {
                        format!(
                            "h or esc closes this - the files live in {}",
                            self.dir.display()
                        )
                    },
                    scale,
                );
                (pick, back)
            });

        // The row: as tall as the picture or the text, whichever is taller, with air around it — the same
        // row the start screen's route list draws, because it is the same kind of line.
        let text_height = ui
            .painter()
            .layout_no_wrap("0".to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .y;
        let row_height = PREVIEW.y.max(text_height) + 2.0 * ROW_PAD_Y;

        // The columns: what the numbers need, measured once for this opening, and what is left for the
        // name. The scroll bar floats over the content in egui, so the room it needs is held back here
        // rather than taken off the rows — the heading row and the rides have to add up to the same thing.
        if self.fixed.len() != COLUMNS.len() {
            self.fixed = column_widths(ui, &self.rows, &font);
        }
        let table = ui.available_width() - SCROLLBAR_ROOM;
        let numbers: f32 = self.fixed.iter().sum();
        let character = ui
            .painter()
            .layout_no_wrap("0123456789".to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
            / 10.0;
        let picture_width = PREVIEW.x + PICTURE_GAP;
        let picture = table - numbers - picture_width >= MIN_NAME_CHARS * character;
        let mut widths = self.fixed.clone();
        widths[NAME_COLUMN] =
            (table - numbers - if picture { picture_width } else { 0.0 }).max(0.0);

        let heading = Row {
            cells: COLUMNS.map(|(heading, _)| heading.to_string()),
            gap_colour: None,
            picture: Vec::new(),
            picked: Picked::File {
                path: PathBuf::new(),
                name: String::new(),
            },
        };
        let (head_rect, _) =
            ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::hover());
        draw_row(
            ui.painter(),
            head_rect,
            &heading,
            &widths,
            picture,
            &font,
            head_colour,
            config.profile.steep_max_pct,
        );

        // What the mouse did to a row this frame, applied after the loop so that the list is not being
        // changed while it is being drawn.
        let mut clicked: Option<usize> = None;
        let mut double: Option<usize> = None;
        // The width fills the drawing area (a table has to), the height shrinks to the rides there are —
        // so a full list runs off the bottom as it should, and a short one leaves the foot of the screen
        // to what is left to say.
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show_rows(ui, row_height, self.rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = ROW_SPACE;
                for index in range {
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(table, row_height), egui::Sense::click());
                    // The plate every other list in the app draws: the row the pointer is over, and the
                    // row that is picked.
                    let picked = pickable && index == self.selected;
                    let visuals = ui.style().interact_selectable(&response, picked);
                    let painter = ui.painter();
                    if response.hovered() || picked {
                        painter.rect(
                            rect,
                            visuals.corner_radius,
                            visuals.weak_bg_fill,
                            visuals.bg_stroke,
                            egui::StrokeKind::Inside,
                        );
                    }
                    draw_row(
                        painter,
                        rect,
                        &self.rows[index],
                        &widths,
                        picture,
                        &font,
                        row_colour,
                        config.profile.steep_max_pct,
                    );
                    if response.clicked() {
                        clicked = Some(index);
                    }
                    if response.double_clicked() {
                        double = Some(index);
                    }
                }
            });
        if let Some(index) = clicked {
            self.selected = index;
        }
        if let Some(index) = double.filter(|_| pickable) {
            self.selected = index;
            action = HistoryAction::Pick(self.rows[index].picked.clone());
        }

        let entered = pickable
            && ui.input(|input| {
                input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
            });
        if back {
            action = HistoryAction::Close;
        } else if (entered || pick) && !self.rows.is_empty() {
            action = HistoryAction::Pick(self.rows[self.selected].picked.clone());
        }
        action
    }
}

/// How wide each column of the table has to be: the widest thing in it — its heading or any ride's value —
/// plus the air that separates it from the next one.
///
/// Measured rather than guessed from a number of characters, because "2026-10-25 14:03" is sixteen narrow
/// characters and "1:23:45" is seven wide ones, and a table whose columns line up is the whole point of
/// it. egui keeps the laid-out text of a string around, so measuring the same ride twice is a lookup.
fn column_widths(ui: &Ui, rows: &[Row], font: &FontId) -> Vec<f32> {
    let width_of = |text: &str| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
            .size()
            .x
    };
    COLUMNS
        .iter()
        .enumerate()
        .map(|(index, (heading, _))| {
            if index == NAME_COLUMN {
                return 0.0;
            }
            let widest = rows
                .iter()
                .map(|row| width_of(&row.cells[index]))
                .fold(width_of(heading), f32::max);
            widest + COLUMN_GAP
        })
        .collect()
}

/// One row of the table: the picture in its column, then the cells, each in its own column and each
/// aligned the way its column says.
#[allow(clippy::too_many_arguments)]
fn draw_row(
    painter: &egui::Painter,
    rect: Rect,
    row: &Row,
    widths: &[f32],
    picture: bool,
    font: &FontId,
    colour: Color32,
    steep_max_pct: f64,
) {
    let mut x = rect.left();
    if picture {
        // The column is reserved whether or not this ride has a picture, so that the heading row and the
        // rides are laid out to the same widths — a table whose heading sits 73 px to the left of its
        // values is worse than no heading at all.
        if !row.picture.is_empty() {
            let plate =
                Rect::from_min_size(egui::pos2(x, rect.center().y - PREVIEW.y / 2.0), PREVIEW);
            crate::ui::profile::preview(painter, plate, &row.picture, steep_max_pct);
        }
        x += PREVIEW.x + PICTURE_GAP;
    }
    for (index, (_, right_aligned)) in COLUMNS.iter().enumerate() {
        let width = widths[index];
        let colour = match index {
            GAP_COLUMN => row.gap_colour.unwrap_or(colour),
            _ => colour,
        };
        let galley = if index == NAME_COLUMN {
            // The one cell that is cut: a name longer than its column ends in an ellipsis instead of
            // pushing the numbers out of the window. `truncate_at_width` and not `LayoutJob::simple(…,
            // width)`: the simple form *wraps* onto a second line (measured: a 46-character name at
            // 120 px width came back as four rows), which would make that one row taller than its
            // neighbours instead of cutting the name.
            painter.layout_job(egui::text::LayoutJob {
                wrap: egui::text::TextWrapping::truncate_at_width(width),
                ..egui::text::LayoutJob::simple(
                    row.cells[index].clone(),
                    font.clone(),
                    colour,
                    width,
                )
            })
        } else {
            painter.layout_no_wrap(row.cells[index].clone(), font.clone(), colour)
        };
        let y = rect.center().y - galley.size().y / 2.0;
        let pos = if *right_aligned {
            egui::pos2(x + width - galley.size().x, y)
        } else {
            egui::pos2(x, y)
        };
        painter.galley(pos, galley, colour);
        x += width;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::{RideMeta, RideSummary};
    use egui::{Event, Key, pos2, vec2};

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
            &egui::Context::default(),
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
        // And the table runs to the right edge of its drawing area, give or take the strip kept free for
        // the floating scroll bar.
        let widest = drawn.iter().map(right).fold(0.0f32, f32::max);
        let area = 1400.0 - SCROLLBAR_ROOM;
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
            &egui::Context::default(),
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
            &egui::Context::default(),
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
        let ctx = egui::Context::default();
        let (_, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        assert!(
            ctx.has_requested_repaint(),
            "the list asks for the frame that settles its foot"
        );
        let (shapes, _) = frame(&ctx, &mut screen, &config, true, vec![]);

        let buttons: Vec<Rect> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.corner_radius == egui::CornerRadius::same(6) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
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
            .any(|text| text.galley.text().starts_with("Back ("));
        assert!(back, "the list offers a way back");

        // And the foot stays where it put itself: another frame changes nothing, which is what makes the
        // one frame asked for above enough.
        let (again, _) = frame(&ctx, &mut screen, &config, true, vec![]);
        let buttons_again: Vec<Rect> = again
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.corner_radius == egui::CornerRadius::same(6) => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(buttons, buttons_again, "the foot does not move again");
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
        let mut output = egui::Context::default().run_ui(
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
        let ctx = egui::Context::default();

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

    /// The mouse: the row under the pointer is drawn as the row under the pointer, a click picks it, and a
    /// second click rides it. Without that answer to the pointer the table can only be read with a
    /// keyboard, which is not what a rider looking at a list of rides expects.
    #[test]
    fn the_mouse_picks_a_row_and_a_second_click_rides_it() {
        let (config, built_in) = two_rides("mouse");
        let mut screen = HistoryScreen::new();
        screen.load(&config, &config.data_dir().join("rides"));
        let ctx = egui::Context::default();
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
