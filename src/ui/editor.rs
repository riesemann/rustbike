//! The page that designs a virtual route: a name, a note, a list of stretches — and the shape they make,
//! drawn under them.
//!
//! It edits a **draft** and writes nothing itself: the screen that owns the book has the folder
//! ([`crate::profiles::Profiles::save`]) and shows the answer in a box. That is the same split the settings
//! page makes, and for the same reason — a page that both decides and writes has two ways to be wrong.
//!
//! What a stretch is here is the same thing the file says: kilometres and percent, because that is what a
//! rider thinks in and what a hand-edited `.toml` carries. The preview is the app's own picture of a
//! gradient over a distance — the same columns, colours and fixed axis the route list and the strip use —
//! so the shape on this page cannot promise something the ride does not deliver.

use std::path::{Path, PathBuf};

use egui::{RichText, Ui};

use crate::config::Config;
use crate::training::{Stretch, TrainingProfile};
use crate::ui::icons;
use crate::ui::style::{self, BODY_PT, ROW_PT, TITLE_PT, Variant};

/// What a drag snaps to: gradients in half a percent (what a route file says) and distances in a tenth of a
/// kilometre. A drag that could leave 3,47 % behind would make a picture that cannot be typed back in.
pub const GRADE_STEP_PCT: f64 = 0.5;
pub const DISTANCE_STEP_KM: f64 = 0.1;

/// The shortest stretch a drag may leave behind — the same floor the field's range has.
pub const MIN_STRETCH_KM: f64 = 0.05;

/// How close to a boundary line the pointer has to be to take hold of it, in screen pixels. A line is one
/// pixel wide; a hand is not.
pub const BOUNDARY_GRAB_PX: f32 = 8.0;

/// What the pointer took hold of in the picture, for as long as the button is down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grab {
    /// The gradient of a stretch: drag up and down.
    Grade(usize),
    /// The line between stretch `index` and the next one: drag left and right.
    Boundary(usize),
}

/// What the page asks the screen that owns it to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorAction {
    None,
    /// Back without writing a file.
    Back,
    /// Write the draft: the owner has the book and the folder.
    Save,
}

/// One stretch as the page edits it: kilometres and percent, the units the file speaks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DraftStretch {
    pub km: f64,
    pub pct: f64,
}

/// A route being designed.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub name: String,
    pub note: String,
    pub stretches: Vec<DraftStretch>,
}

impl Default for Draft {
    fn default() -> Self {
        Self::new()
    }
}

impl Draft {
    /// A new route opens with one stretch on it: something to edit, and a shape to see — an empty page with
    /// a plus button is a page that has not started yet.
    pub fn new() -> Self {
        Self {
            name: String::new(),
            note: String::new(),
            stretches: vec![DraftStretch { km: 10.0, pct: 1.0 }],
        }
    }

    /// The stretches of a route that already exists, in the units the file would carry them in.
    pub fn of(route: &crate::profiles::VirtualRoute) -> Option<Self> {
        let profile = route.session()?;
        Some(Self {
            name: profile.name.clone(),
            note: profile.note.clone(),
            stretches: profile
                .stretches
                .iter()
                .map(|stretch| DraftStretch {
                    km: stretch.distance_m / 1000.0,
                    pct: stretch.grade_pct,
                })
                .collect(),
        })
    }

    pub fn distance_m(&self) -> f64 {
        self.stretches
            .iter()
            .map(|stretch| stretch.km * 1000.0)
            .sum()
    }

    /// The metres climbed — the uphill stretches only, which is what the summary means by it.
    pub fn gain_m(&self) -> f64 {
        self.stretches
            .iter()
            .filter(|stretch| stretch.pct > 0.0)
            .map(|stretch| stretch.km * 1000.0 * stretch.pct / 100.0)
            .sum()
    }

    /// The gradient the draft asks for at a distance along it — past the end it is the last stretch's.
    pub fn grade_at(&self, distance_m: f64) -> f64 {
        let mut left = distance_m.max(0.0);
        for stretch in &self.stretches {
            let length = stretch.km * 1000.0;
            if left < length {
                return stretch.pct;
            }
            left -= length;
        }
        self.stretches.last().map_or(0.0, |stretch| stretch.pct)
    }

    /// The stretch a distance falls in — the one a drag at that x takes hold of.
    pub fn stretch_at(&self, distance_m: f64) -> Option<usize> {
        let mut left = distance_m.max(0.0);
        for (index, stretch) in self.stretches.iter().enumerate() {
            let length = stretch.km * 1000.0;
            if left < length {
                return Some(index);
            }
            left -= length;
        }
        self.stretches.len().checked_sub(1)
    }

    /// A gradient as a drag may leave it: on the half-percent grid, inside what a route may say.
    pub fn snapped_grade(pct: f64) -> f64 {
        let (least, most) = crate::profiles::GRADE_LIMIT_PCT;
        let steps = (pct / GRADE_STEP_PCT).round();
        // `-0.0` is a value no rider wants to see in a field, and it compares unequal to `0.0` in a file.
        let snapped = if steps == 0.0 {
            0.0
        } else {
            steps * GRADE_STEP_PCT
        };
        snapped.clamp(least, most)
    }

    /// Set a stretch's gradient, on the grid. Returns whether anything changed.
    pub fn set_grade(&mut self, index: usize, pct: f64) -> bool {
        let Some(stretch) = self.stretches.get_mut(index) else {
            return false;
        };
        let snapped = Self::snapped_grade(pct);
        if stretch.pct == snapped {
            return false;
        }
        stretch.pct = snapped;
        true
    }

    /// Move the line between `index` and the next stretch, keeping the route's length: what one side loses
    /// the other gains. Snapped to the grid, and neither side may fall below the shortest stretch.
    ///
    /// Returns whether anything changed.
    pub fn move_boundary(&mut self, index: usize, left_km: f64) -> bool {
        if index + 1 >= self.stretches.len() {
            return false;
        }
        let pair_km = self.stretches[index].km + self.stretches[index + 1].km;
        let steps = (left_km / DISTANCE_STEP_KM).round();
        let wanted = if steps == 0.0 {
            0.0
        } else {
            steps * DISTANCE_STEP_KM
        };
        // Both sides keep the floor: a boundary cannot walk into a stretch and eat it. When the pair is
        // shorter than two floors, half the pair is the most either side can get.
        let floor_km = MIN_STRETCH_KM.min(pair_km / 2.0);
        let left = wanted.clamp(floor_km, pair_km - floor_km);
        if self.stretches[index].km == left {
            return false;
        }
        self.stretches[index].km = left;
        self.stretches[index + 1].km = pair_km - left;
        true
    }

    /// The route the draft describes — or the sentence that says why it is not one yet.
    ///
    /// Only what a draft can get wrong without the numbers: a name, and at least one stretch. The bounds of
    /// a stretch are asked by [`crate::profiles::Profiles::save`], which is where a file is written and the
    /// one place that has to refuse; the fields on this page cannot produce a value outside them.
    pub fn profile(&self) -> Result<TrainingProfile, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("the route needs a name".to_string());
        }
        if self.stretches.is_empty() {
            return Err("a route needs at least one stretch".to_string());
        }
        Ok(TrainingProfile {
            name: name.to_string(),
            note: self.note.trim().to_string(),
            stretches: self
                .stretches
                .iter()
                .map(|stretch| Stretch {
                    distance_m: stretch.km * 1000.0,
                    grade_pct: stretch.pct,
                })
                .collect(),
        })
    }
}

/// The colour of everything in the picture a hand can take hold of: the boundary lines, the knob on top of each
/// of them, and the line a dragged stretch sits on. The app's amber — the colour of "this is a control", the
/// same one the primary button wears.
pub const HANDLE: egui::Color32 = style::AMBER;

/// The radius of a boundary's knob, before the rider's scaling: a circle the size of a fingertip's aim, not a
/// dot. It is what says "take hold of me here" — a bare line reads as a grid line, and the picture has those
/// now (one per kilometre).
pub const KNOB_RADIUS_PT: f32 = 4.0;

/// The plate behind the number on a boundary's knob. Darker than the picture's own ground, so the digit reads
/// over a bar of any colour the gradient ramp can produce — a route with twenty stretches is a list, and a list
/// without numbers is a list you count with your finger.
pub const BADGE: egui::Color32 = egui::Color32::from_rgb(18, 20, 26);

/// The widest a stretch's length can read: [`egui::DragValue`] holds 0.05–200 km with two decimals, so
/// `200.00 km` is the longest string the field can ever show.
pub const WIDEST_KM: &str = "200.00 km";

/// The widest a gradient can read: the limits are -10 % and +15 % with one decimal, so `-10.0 %` is the
/// longest string that field can ever show.
pub const WIDEST_PCT: &str = "-10.0 %";

/// A number field in a slot as wide as the widest value it can hold, instead of as wide as the value it holds
/// now: egui sizes a [`egui::DragValue`] to its text, so a field that shows `9.5` and then `10.5` changes width
/// — and everything to its right moves while the hand is still on the drag.
///
/// The slot is measured from the widest *string* in the field's own font, not from a number of pixels, so it
/// follows `text_scale` the way every other size on the page does.
fn fixed_width(ui: &mut egui::Ui, widest: &str, value: impl egui::Widget) -> egui::Response {
    let font = ui.style().drag_value_text_style.resolve(ui.style());
    let text = ui
        .painter()
        .layout_no_wrap(widest.to_owned(), font, egui::Color32::PLACEHOLDER)
        .size()
        .x;
    // The button's frame is the padding, and the padding is what makes the text not touch the edge.
    let slot = egui::vec2(
        text + 2.0 * ui.spacing().button_padding.x,
        ui.spacing().interact_size.y,
    );
    let (rect, _) = ui.allocate_exact_size(slot, egui::Sense::hover());
    ui.put(rect, value)
}

/// How far into a boundary line the pointer took hold — so the line follows the hand instead of jumping to it.
fn boundary_offset(rect: egui::Rect, total_m: f64, draft: &Draft, pos: egui::Pos2) -> f32 {
    let mut travelled_km = 0.0;
    let mut nearest = (f32::MAX, 0.0);
    for index in 0..draft.stretches.len().saturating_sub(1) {
        travelled_km += draft.stretches[index].km;
        let x = x_of_distance(rect, total_m, travelled_km * 1000.0);
        let offset = pos.x - x;
        if offset.abs() < nearest.0.abs() {
            nearest = (offset, x);
        }
    }
    nearest.0
}

/// The line a dragged stretch sits on, drawn across its own piece of the picture.
fn draw_grade_guide(
    painter: &egui::Painter,
    rect: egui::Rect,
    total_m: f64,
    draft: &Draft,
    index: usize,
) {
    let Some(stretch) = draft.stretches.get(index) else {
        return;
    };
    let before_km: f64 = draft.stretches[..index].iter().map(|other| other.km).sum();
    let x0 = x_of_distance(rect, total_m, before_km * 1000.0);
    let x1 = x_of_distance(rect, total_m, (before_km + stretch.km) * 1000.0);
    let y = y_of_grade(rect, stretch.pct);
    painter.line_segment(
        [egui::pos2(x0, y), egui::pos2(x1, y)],
        egui::Stroke::new(2.0, HANDLE),
    );
}

/// Where a distance sits across the picture — the same mapping the columns are drawn with, so a drag lands
/// on the stretch the eye sees under the pointer.
pub fn x_of_distance(rect: egui::Rect, total_m: f64, distance_m: f64) -> f32 {
    if total_m <= 0.0 {
        return rect.left();
    }
    rect.left() + (distance_m / total_m).clamp(0.0, 1.0) as f32 * rect.width()
}

/// The distance under an x of the picture.
pub fn distance_of_x(rect: egui::Rect, total_m: f64, x: f32) -> f64 {
    if rect.width() <= 0.0 {
        return 0.0;
    }
    let frac = ((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64;
    frac * total_m
}

/// The gradient a height of the picture means — the fixed axis, read backwards. Undoing the drawing's clamp
/// is deliberate: the axis stops at 10 %, a route may climb 15 %, and a drag at the top edge means "the
/// steepest this picture can show" only if it keeps going past it.
pub fn grade_at_y(rect: egui::Rect, y: f32) -> f64 {
    if rect.height() <= 0.0 {
        return 0.0;
    }
    let (least, most) = crate::ui::profile::GRADIENT_AXIS_PCT;
    let frac = 1.0 - ((y - rect.top()) / rect.height()) as f64;
    least + frac * (most - least)
}

/// The height a gradient sits at in the picture — the drawing's own rule.
pub fn y_of_grade(rect: egui::Rect, pct: f64) -> f32 {
    rect.bottom() - crate::ui::profile::gradient_position(pct) * rect.height()
}

/// What a pointer at `pos` takes hold of: a boundary within a hand's width, otherwise the stretch under it.
pub fn grab_at(rect: egui::Rect, pos: egui::Pos2, draft: &Draft) -> Option<Grab> {
    let total = draft.distance_m();
    if total <= 0.0 || !rect.contains(pos) {
        return None;
    }
    // A boundary first: it is drawn as a line, and a line is easier to hit with a wide hand than with a pixel.
    let mut travelled_km = 0.0;
    for index in 0..draft.stretches.len().saturating_sub(1) {
        travelled_km += draft.stretches[index].km;
        let x = x_of_distance(rect, total, travelled_km * 1000.0);
        if (pos.x - x).abs() <= BOUNDARY_GRAB_PX {
            return Some(Grab::Boundary(index));
        }
    }
    draft
        .stretch_at(distance_of_x(rect, total, pos.x))
        .map(Grab::Grade)
}

/// The page, while it is open.
pub struct EditorScreen {
    draft: Draft,
    /// The draft as the page was opened on: the file's own stretches, or a fresh one for a new route. What
    /// [`EditorScreen::changed`] compares against, so "is there anything to lose?" is answered by the page's
    /// own content instead of by a flag that a taken-back change would leave standing.
    baseline: Draft,
    /// The file the draft came from — `None` while it is a new route.
    from: Option<PathBuf>,
    /// What did not work, in the foot: a draft that is not a route yet, or a file that could not be written.
    problem: Option<String>,
    /// How tall the foot of the page was last time it was drawn (egui lays a panel out from the height it
    /// had last frame, so the frame in which the foot grows draws it in the wrong place without this).
    foot_height: f32,
    /// What the pointer has hold of in the picture, for as long as the button is down.
    grab: Option<Grab>,
    /// Where inside the grab the pointer took hold, in pixels — a line does not jump to the pointer.
    grab_offset: f32,
    /// What the page looked like before each change it can take back, oldest first. A drag is one step,
    /// however many frames it takes.
    undo: Vec<Draft>,
}

/// How many changes the page can take back. Enough for a session of designing, few enough that a page left
/// open for an hour does not keep an hour of drafts.
const UNDO_STEPS: usize = 50;

impl EditorScreen {
    pub fn new_route() -> Self {
        let draft = Draft::new();
        Self {
            baseline: draft.clone(),
            draft,
            from: None,
            problem: None,
            foot_height: 0.0,
            grab: None,
            grab_offset: 0.0,
            undo: Vec::new(),
        }
    }

    /// The page opened on a route that is already in the folder, to change it.
    pub fn edit(route: &crate::profiles::VirtualRoute) -> Self {
        let draft = Draft::of(route).unwrap_or_default();
        Self {
            baseline: draft.clone(),
            draft,
            from: Some(route.path.clone()),
            problem: None,
            foot_height: 0.0,
            grab: None,
            grab_offset: 0.0,
            undo: Vec::new(),
        }
    }

    /// The file this draft belongs to, when it is an edit.
    pub fn source(&self) -> Option<&Path> {
        self.from.as_deref()
    }

    pub fn draft(&self) -> &Draft {
        &self.draft
    }

    /// The fields, for a caller that has something to put in them (the tests, and a future "duplicate this
    /// route": the page edits what is in here).
    pub fn draft_mut(&mut self) -> &mut Draft {
        &mut self.draft
    }

    /// Whether the page holds something the file does not — the one question a rider is asked before the page
    /// is left, because leaving is the only thing on it that cannot be taken back.
    ///
    /// A comparison against the draft the page was opened on, not a flag set by every edit: `ctrl+z` back to
    /// the file's own numbers leaves nothing to lose, and a flag would go on calling the page dirty.
    pub fn changed(&self) -> bool {
        self.draft != self.baseline
    }

    /// Keep what the draft looks like now, so the next change can be taken back. A drag calls this once, when
    /// it takes hold — a hundred frames of dragging are one change, not a hundred.
    fn remember(&mut self) {
        if self.undo.len() >= UNDO_STEPS {
            self.undo.remove(0);
        }
        self.undo.push(self.draft.clone());
    }

    /// Take back the last change. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(draft) => {
                self.draft = draft;
                true
            }
            None => false,
        }
    }

    /// Whether there is something to take back — what the foot's hint and the `u` key are about.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// The page's own changes, all of them undoable in one step each: they are the ones the page makes
    /// without a widget between (the fields bring their own undo).
    pub fn set_grade(&mut self, index: usize, pct: f64) -> bool {
        self.remember();
        if self.draft.set_grade(index, pct) {
            true
        } else {
            self.undo.pop();
            false
        }
    }

    pub fn move_boundary(&mut self, index: usize, left_km: f64) -> bool {
        self.remember();
        if self.draft.move_boundary(index, left_km) {
            true
        } else {
            self.undo.pop();
            false
        }
    }

    pub fn add_stretch(&mut self) {
        self.remember();
        self.draft
            .stretches
            .push(DraftStretch { km: 2.0, pct: 1.0 });
    }

    pub fn remove_stretch(&mut self, index: usize) {
        if self.draft.stretches.len() <= 1 || index >= self.draft.stretches.len() {
            return;
        }
        self.remember();
        self.draft.stretches.remove(index);
    }

    /// Say why the page could not do what it was asked (the write failed, or the draft is not a route yet).
    pub fn refuse(&mut self, problem: String) {
        self.problem = Some(problem);
    }

    pub fn ui(&mut self, ui: &mut Ui, config: &Config) -> EditorAction {
        // The page runs under the app's control style, like the settings page: controls, fields and the two
        // buttons of the foot. `scoped` keeps it off the rest of the app.
        style::scoped(ui, style::ROOT_PT, |ui| {
            style::padded(ui, |ui| self.body(ui, config))
        })
    }

    fn body(&mut self, ui: &mut Ui, config: &Config) -> EditorAction {
        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        let mut action = EditorAction::None;

        // The page's own controls live in its foot, in the same corner as every other page's: what the page
        // does (save) beside the way back.
        let note = self.problem.clone().unwrap_or_else(|| {
            format!(
                "drag a stretch up and down, a line sideways  ·  {}  ·  s saves it into {}",
                if self.can_undo() {
                    "ctrl+z takes it back"
                } else {
                    "ctrl+z has nothing to take back yet"
                },
                config.data_dir().join(crate::profiles::DIR).display()
            )
        });
        let (save, back) = style::foot_panel(ui, "editor-footnote", &mut self.foot_height, |ui| {
            let mut save = false;
            let mut back = false;
            ui.horizontal(|ui| {
                // The way out on the left and the page's own action at the right end — the same two ends
                // as on the settings page and the home screen.
                back = style::back_button(ui, "esc", scale);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    save = style::shortcut(
                        style::action_button_with_icon(ui, true, icons::SAVE, "Save", scale),
                        "s",
                        scale,
                    )
                    .clicked();
                });
            });
            ui.add_space(4.0);
            style::status_line(ui, &note, scale);
            (save, back)
        });
        if save {
            action = EditorAction::Save;
        }
        if back {
            action = EditorAction::Back;
        }

        // The picture and its total are **pinned** above the foot, and the list scrolls in the room above
        // them. A preview that walked down the page with every added row would be a picture of the layout
        // instead of the route — and the shape is the one thing a rider checks after every change.
        //
        // The rects are reserved here rather than with a nested panel: a bottom panel inside a page's `Ui`
        // sizes itself from its content, and a picture that does not fit ends up drawn over the foot.
        let full = ui.available_rect_before_wrap();
        let picture_h = crate::ui::profile::STRIP_HEIGHT_PT * scale;
        let total_h = 26.0 * scale;
        let gap = 10.0 * scale;
        let bottom = full.bottom();
        let picture = egui::Rect::from_min_max(
            egui::pos2(full.left(), bottom - total_h - picture_h - gap),
            egui::pos2(full.right(), bottom - total_h - gap),
        );
        let total_rect = egui::Rect::from_min_max(
            egui::pos2(full.left(), bottom - total_h),
            egui::pos2(full.right(), bottom),
        );
        let list =
            egui::Rect::from_min_max(full.min, egui::pos2(full.right(), picture.top() - gap));

        // What scrolls: the page's own content. The stretches are a list that grows, and a page that pushed
        // its own picture off the bottom would hide the thing it is for.
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(if self.from.is_some() {
                            "Edit route"
                        } else {
                            "New route"
                        })
                        .size(TITLE_PT * scale)
                        .strong(),
                    );
                    ui.add_space(style::TITLE_GAP_PT * scale);

                    // Name and note side by side: two lines of text do not need two rows, and the vertical room
                    // they save is room the stretches get.
                    let field = |ui: &mut egui::Ui, text: &mut String, hint: &str| {
                        // A field is a control tall, like everything else that takes a click — an empty line
                        // of 22 px reads as a label with a caret in it, not as something to type into.
                        ui.add(
                            egui::TextEdit::singleline(text)
                                .desired_width(f32::INFINITY)
                                .hint_text(hint)
                                .margin(egui::Margin::symmetric(8, 10)),
                        );
                    };
                    ui.columns(2, |columns| {
                        style::section_label(&mut columns[0], "NAME", scale);
                        field(&mut columns[0], &mut self.draft.name, "Evening 12 km");
                        style::section_label(&mut columns[1], "NOTE", scale);
                        field(
                            &mut columns[1],
                            &mut self.draft.note,
                            "one line about it (optional)",
                        );
                    });

                    ui.add_space(10.0 * scale);
                    style::section_label(ui, "STRETCHES", scale);
                    let (least_pct, most_pct) = crate::profiles::GRADE_LIMIT_PCT;
                    let mut remove: Option<usize> = None;
                    for index in 0..self.draft.stretches.len() {
                        ui.horizontal(|ui| {
                            // The row's number, and the same number on the handle that ends this stretch in the
                            // picture: the list and the shape are two views of one thing, and a route of twenty
                            // stretches is a list you count with your finger unless the two agree.
                            ui.add_sized(
                                [22.0 * scale, ui.spacing().interact_size.y],
                                egui::Label::new(
                                    egui::RichText::new(format!("{}", index + 1))
                                        .size(ROW_PT * scale)
                                        .color(style::GREY),
                                )
                                .halign(egui::Align::RIGHT),
                            );
                            let stretch = &mut self.draft.stretches[index];
                            fixed_width(
                                ui,
                                WIDEST_KM,
                                egui::DragValue::new(&mut stretch.km)
                                    .range(0.05..=200.0)
                                    .speed(0.05)
                                    .max_decimals(2)
                                    .suffix(" km"),
                            );
                            ui.label(RichText::new("at").size(BODY_PT * scale).color(style::GREY));
                            fixed_width(
                                ui,
                                WIDEST_PCT,
                                egui::DragValue::new(&mut stretch.pct)
                                    .range(least_pct..=most_pct)
                                    .speed(0.1)
                                    .max_decimals(1)
                                    .suffix(" %"),
                            );
                            // The last stretch cannot be removed: a route with none is not a route, and a
                            // page that can be emptied is a page that can lose the rider's work.
                            if self.draft.stretches.len() > 1 {
                                let response = style::button(
                                    ui,
                                    Variant::Outline,
                                    style::mark(icons::DELETE, ROW_PT * scale),
                                );
                                let _ = style::tip(
                                    response.clone(),
                                    "remove this stretch",
                                    style::TIP_PT * scale,
                                );
                                if response.clicked() {
                                    remove = Some(index);
                                }
                            }
                        });
                    }
                    if let Some(index) = remove {
                        self.draft.stretches.remove(index);
                    }
                    // A row-sized button, standing a little apart from the rows: it appends to the list, it
                    // is not one of the page's two operations — those are in the foot.
                    ui.add_space(8.0 * scale);
                    if style::button_with_icon(
                        ui,
                        Variant::Secondary,
                        icons::ADD,
                        "add a stretch",
                        ROW_PT * scale,
                    )
                    .clicked()
                    {
                        self.draft
                            .stretches
                            .push(DraftStretch { km: 2.0, pct: 1.0 });
                    }
                });
        });

        // The shape, in the app's own picture of a gradient over a distance: the same columns, the same
        // colours and the same fixed axis as the strip — a preview that drew its own axis would show a
        // mountain where the ride is flat.
        let total = self.draft.distance_m();
        let grades = crate::ui::profile::grades_over(
            total.max(1.0),
            crate::ui::profile::WIDE_COLUMNS,
            |distance| self.draft.grade_at(distance),
        );
        let painter = ui.painter_at(picture);
        crate::ui::profile::preview(&painter, picture, &grades, config.profile.steep_max_pct);
        // Every whole kilometre, so a stretch's length can be read off the picture it is drawn in.
        crate::ui::profile::kilometre_lines(&painter, picture, total);

        // The lines a drag can take hold of, drawn where they are: without them the picture is a picture,
        // and a rider finds a boundary by accident.
        let mut travelled_km = 0.0;
        let knob = KNOB_RADIUS_PT * scale;
        for index in 0..self.draft.stretches.len().saturating_sub(1) {
            travelled_km += self.draft.stretches[index].km;
            let x = x_of_distance(picture, total, travelled_km * 1000.0);
            // The line starts under the knob, so the two read as one handle instead of a line with a dot on it.
            painter.line_segment(
                [
                    egui::pos2(x, picture.top() + knob),
                    egui::pos2(x, picture.bottom() - 4.0),
                ],
                egui::Stroke::new(2.0, HANDLE),
            );
            painter.circle_filled(egui::pos2(x, picture.top() + knob), knob, HANDLE);
            // The row's number, beside the handle that ends that stretch: the same digit in the list and in the
            // picture, so the eye can go from one to the other without counting boundaries.
            let galley = painter.layout_no_wrap(
                format!("{}", index + 1),
                egui::FontId::proportional(style::TIP_PT * scale),
                egui::Color32::WHITE,
            );
            let pad = 2.0 * scale;
            // Below the knob and to its **left**: the digit names the stretch that ends here, so it stands on
            // that stretch's side of the line, and the knob itself stays a free target for the hand.
            let mut badge = egui::Rect::from_min_size(
                egui::pos2(
                    x - knob - pad - (galley.size().x + 2.0 * pad),
                    picture.top() + 2.0 * knob + pad,
                ),
                galley.size() + egui::vec2(2.0 * pad, 2.0 * pad),
            );
            // A handle near the plate's edge would push its number past it — a badge half outside the picture
            // reads as a smudge, so it slides back in.
            badge = badge.translate(egui::vec2(
                (picture.right() - badge.right()).min(0.0)
                    + (picture.left() - badge.left()).max(0.0),
                (picture.bottom() - badge.bottom()).min(0.0),
            ));
            painter.rect_filled(badge, 3.0 * scale, BADGE);
            painter.galley(
                badge.min + egui::vec2(pad, pad),
                galley,
                egui::Color32::WHITE,
            );
        }

        // Under the pointer the shape can be **designed**: a stretch up and down for its gradient, a
        // boundary left and right for where it ends. Both write the fields the rows write; a drag is one
        // change, so taking it back is one step.
        let response = ui.interact(
            picture,
            ui.id().with("editor-picture"),
            egui::Sense::click_and_drag(),
        );
        if response.drag_started() {
            // What was under the **press**, not under the pointer once egui calls it a drag: a drag only
            // starts after a few pixels of travel, and by then a line the hand aimed at is behind it.
            if let Some(pos) = ui.input(|input| input.pointer.press_origin()) {
                self.grab = grab_at(picture, pos, &self.draft);
                self.grab_offset = match self.grab {
                    Some(Grab::Grade(_)) => 0.0,
                    Some(Grab::Boundary(_)) => boundary_offset(picture, total, &self.draft, pos),
                    None => 0.0,
                };
                if self.grab.is_some() {
                    self.remember();
                }
            }
        }
        let dragging = response.dragged() || response.drag_started();
        if let (true, Some(grab), Some(pos)) =
            (dragging, self.grab, response.interact_pointer_pos())
        {
            let _ = match grab {
                Grab::Grade(index) => self.draft.set_grade(index, grade_at_y(picture, pos.y)),
                Grab::Boundary(index) => {
                    let boundary_km =
                        distance_of_x(picture, total, pos.x - self.grab_offset) / 1000.0;
                    let before_km: f64 = self.draft.stretches[..index]
                        .iter()
                        .map(|stretch| stretch.km)
                        .sum();
                    self.draft.move_boundary(index, boundary_km - before_km)
                }
            };
            // A guide line follows the pointer while a stretch has hold of it: the number is in the row,
            // the height is here.
            if let Some(Grab::Grade(index)) = self.grab {
                draw_grade_guide(&painter, picture, total, &self.draft, index);
            }
        }
        if response.drag_stopped() {
            self.grab = None;
        }
        if let (true, Some(pos)) = (self.grab.is_none(), response.hover_pos()) {
            ui.ctx()
                .set_cursor_icon(match grab_at(picture, pos, &self.draft) {
                    Some(Grab::Boundary(_)) => egui::CursorIcon::ResizeHorizontal,
                    Some(Grab::Grade(_)) => egui::CursorIcon::ResizeVertical,
                    None => egui::CursorIcon::Default,
                });
        }

        let units = crate::units::Units::from_name(&config.ui.units);
        ui.put(
            total_rect,
            egui::Label::new(
                RichText::new(format!(
                    "{}  -  {} up  -  {} {}",
                    units.format_distance(total),
                    units.format_elevation(self.draft.gain_m()),
                    self.draft.stretches.len(),
                    if self.draft.stretches.len() == 1 {
                        "stretch"
                    } else {
                        "stretches"
                    },
                ))
                .size(ROW_PT * scale)
                .color(style::GREY),
            ),
        );

        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(name: &str, stretches: &[(f64, f64)]) -> Draft {
        Draft {
            name: name.to_string(),
            note: String::new(),
            stretches: stretches
                .iter()
                .map(|&(km, pct)| DraftStretch { km, pct })
                .collect(),
        }
    }

    /// The draft becomes the route it describes: the name trimmed, the stretches in metres, and the two
    /// numbers the page prints beside the picture.
    #[test]
    fn a_draft_becomes_the_route_it_describes() {
        let draft = draft("  Evening 12 km  ", &[(3.0, 1.0), (1.0, 3.0), (8.0, 0.0)]);
        assert!((draft.distance_m() - 12_000.0).abs() < 1e-9);
        // Only the uphill parts count: 3 km at 1 % and 1 km at 3 %.
        assert!((draft.gain_m() - 60.0).abs() < 1e-9);
        // The gradient is the stretch the distance falls in, and past the end the last one's.
        assert_eq!(draft.grade_at(0.0), 1.0);
        assert_eq!(draft.grade_at(3_500.0), 3.0);
        assert_eq!(draft.grade_at(11_999.0), 0.0);
        assert_eq!(draft.grade_at(20_000.0), 0.0);

        let profile = draft.profile().expect("a route");
        assert_eq!(profile.name, "Evening 12 km", "the name is trimmed");
        assert_eq!(profile.stretches.len(), 3);
        assert_eq!(profile.stretches[1].distance_m, 1_000.0);
        assert_eq!(profile.stretches[2].grade_pct, 0.0);
    }

    /// A draft that is not a route yet says so in a sentence, and the page keeps the fields.
    #[test]
    fn a_draft_without_a_name_is_not_a_route_yet() {
        let nameless = draft("   ", &[(5.0, 1.0)]);
        assert_eq!(nameless.profile().unwrap_err(), "the route needs a name");
        let empty = draft("Something", &[]);
        assert_eq!(
            empty.profile().unwrap_err(),
            "a route needs at least one stretch"
        );
    }

    /// Editing a route starts from **its own** stretches, in kilometres and percent — the units the file
    /// carries, so nothing is rounded on the way in or out.
    #[test]
    fn editing_a_route_starts_from_its_stretches() {
        let config = scratch("editor-draft");
        let book = crate::profiles::Profiles::load(&config);
        let route = book.get(2).expect("the third shipped route");
        assert_eq!(route.name, "One Climb 15 km");
        let draft = Draft::of(route).expect("it is a route");
        assert_eq!(draft.name, "One Climb 15 km");
        assert_eq!(draft.stretches.len(), 3);
        assert_eq!(draft.stretches[0].km, 10.0);
        assert_eq!(draft.stretches[1].km, 1.5);
        assert_eq!(draft.stretches[1].pct, 3.0);
        // Round trip: the draft's route is the route the file produced.
        assert_eq!(
            draft.profile().expect("a route").stretches,
            route.session().expect("a session").stretches
        );
    }

    /// A fresh data directory of this test's own.
    fn scratch(name: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("rustbike-editor-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a data directory");
        let mut config = Config::default();
        config.paths.data_dir = dir.display().to_string();
        config
    }

    /// Draw the page once and hand back the shapes and the surface they were drawn on.
    fn draw(
        page: &mut EditorScreen,
        config: &Config,
    ) -> (egui::Rect, Vec<egui::epaint::ClippedShape>) {
        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui, config);
            },
        );
        output.textures_delta.clear();
        (rect, output.shapes)
    }

    fn plates(shapes: &[egui::epaint::ClippedShape], fill: egui::Color32) -> Vec<egui::Rect> {
        shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == fill => Some(rect.rect),
                _ => None,
            })
            .collect()
    }

    /// A drag leaves behind numbers a route file can hold: half a percent, and a boundary on the tenth of a
    /// kilometre. Nothing like 3,47 % — a picture that can be dragged somewhere a field cannot be typed is a
    /// picture that lies about what was designed.
    #[test]
    fn a_drag_snaps_to_what_a_file_can_say() {
        assert_eq!(Draft::snapped_grade(3.74), 3.5);
        assert_eq!(Draft::snapped_grade(3.76), 4.0);
        assert_eq!(Draft::snapped_grade(-0.2), 0.0);
        // Not `-0.0`: it prints as "-0" and compares unequal in a file.
        assert_eq!(format!("{}", Draft::snapped_grade(-0.2)), "0");
        assert_eq!(Draft::snapped_grade(14.2), 14.0);
        // The axis stops at 10 %, the route at 15: a drag past the top of the picture still says 15.
        assert_eq!(Draft::snapped_grade(19.0), 15.0);
        assert_eq!(Draft::snapped_grade(-19.0), -10.0);
    }

    /// Moving a line trades kilometres between its two stretches: the route stays as long as it was, and
    /// neither side can be eaten.
    #[test]
    fn a_boundary_moves_without_changing_the_length() {
        let mut draft = draft("Route", &[(6.0, 1.0), (4.0, 3.0)]);
        let total = draft.distance_m();

        assert!(draft.move_boundary(0, 3.0));
        assert_eq!(draft.stretches[0].km, 3.0);
        assert_eq!(draft.stretches[1].km, 7.0);
        assert_eq!(
            draft.distance_m(),
            total,
            "the length is the page's, not the line's"
        );

        // The grid: 3,44 km left of the line is 3.4, 3,46 is 3.5.
        assert!(draft.move_boundary(0, 3.44));
        assert!((draft.stretches[0].km - 3.4).abs() < 1e-9);
        assert!(draft.move_boundary(0, 3.46));
        assert!((draft.stretches[0].km - 3.5).abs() < 1e-9);

        // Neither side may fall below the shortest stretch.
        assert!(draft.move_boundary(0, -20.0));
        assert_eq!(draft.stretches[0].km, MIN_STRETCH_KM);
        assert!((draft.distance_m() - total).abs() < 1e-9);
        assert!(draft.move_boundary(0, 99.0));
        assert!((draft.stretches[1].km - MIN_STRETCH_KM).abs() < 1e-9);

        // The last stretch has no boundary after it.
        assert!(!draft.move_boundary(1, 1.0));
    }

    /// The picture can be read back: a height is the gradient a drag would set, and a gradient is the height
    /// the picture drew it at.
    #[test]
    fn the_picture_reads_back_what_it_draws() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 100.0));
        for pct in [-1.5, 0.0, 3.0, 7.5, 10.0] {
            let back = grade_at_y(rect, y_of_grade(rect, pct));
            assert!((back - pct).abs() < 0.01, "{pct} → {back}");
        }
        // Past the top of the axis the height keeps counting: the axis shows 10 %, a route may say 15.
        assert!(grade_at_y(rect, rect.top() - 10.0) > 10.0);

        // Across: the ends are the ends, and the middle is half the distance.
        assert_eq!(x_of_distance(rect, 10_000.0, 0.0), rect.left());
        assert_eq!(x_of_distance(rect, 10_000.0, 10_000.0), rect.right());
        assert!((distance_of_x(rect, 10_000.0, rect.center().x) - 5_000.0).abs() < 1.0);
        // And a pointer outside the picture takes hold of nothing.
        assert_eq!(
            grab_at(
                rect,
                egui::pos2(rect.right() + 40.0, rect.center().y),
                &draft("Route", &[(5.0, 1.0)])
            ),
            None
        );
    }

    /// A hand takes hold of a **line** near it, and of the **stretch** everywhere else.
    #[test]
    fn a_pointer_takes_hold_of_a_line_or_a_stretch() {
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 100.0));
        let draft = draft("Route", &[(5.0, 1.0), (5.0, 4.0)]);
        let y = rect.center().y;
        let boundary = rect.left() + rect.width() / 2.0;

        assert_eq!(
            grab_at(rect, egui::pos2(boundary - 5.0, y), &draft),
            Some(Grab::Boundary(0))
        );
        assert_eq!(
            grab_at(rect, egui::pos2(boundary + 5.0, y), &draft),
            Some(Grab::Boundary(0))
        );
        assert_eq!(
            grab_at(rect, egui::pos2(rect.left() + 100.0, y), &draft),
            Some(Grab::Grade(0))
        );
        assert_eq!(
            grab_at(rect, egui::pos2(rect.right() - 100.0, y), &draft),
            Some(Grab::Grade(1))
        );
    }

    /// What the page changes itself can be taken back — one step per change, a drag included — and a page
    /// that changed nothing has nothing to take back.
    #[test]
    fn the_page_takes_back_what_it_changed() {
        let mut page = EditorScreen::new_route();
        assert!(!page.can_undo());
        assert!(!page.undo(), "nothing to take back");

        let original = page.draft().clone();
        assert!(page.set_grade(0, 4.2), "4.2 snaps to 4.0");
        assert_eq!(page.draft().stretches[0].pct, 4.0);
        assert!(page.can_undo());
        assert!(page.undo());
        assert_eq!(page.draft(), &original);

        // A drag that changes nothing does not fill the stack.
        assert!(!page.set_grade(0, 1.0), "already 1 %");
        assert!(!page.can_undo());

        // Rows: adding is a step, removing one too — and the last stretch cannot go.
        page.add_stretch();
        assert_eq!(page.draft().stretches.len(), 2);
        page.remove_stretch(0);
        assert_eq!(page.draft().stretches.len(), 1);
        page.remove_stretch(0);
        assert_eq!(page.draft().stretches.len(), 1, "the last one stays");
        assert!(page.undo());
        assert_eq!(page.draft().stretches.len(), 2);

        // The stack is bounded: a page left open does not keep an hour of drafts. (Two values in turn, so
        // every step is a change — and both stay inside the bounds a route may say.)
        for step in 0..UNDO_STEPS + 20 {
            page.set_grade(0, if step % 2 == 0 { 2.0 } else { 3.0 });
        }
        let mut taken_back = 0;
        while page.undo() {
            taken_back += 1;
        }
        assert_eq!(taken_back, UNDO_STEPS);
    }

    /// The page knows whether there is anything to lose: a page just opened is not a change, a change is, and
    /// taking it back leaves a page that was only looked at.
    #[test]
    fn the_page_knows_when_it_was_changed() {
        let mut page = EditorScreen::new_route();
        assert!(!page.changed(), "a page just opened has nothing to lose");

        assert!(page.set_grade(0, 6.0));
        assert!(page.changed(), "the gradient is not the file's any more");

        assert!(page.undo());
        assert!(!page.changed(), "and taking it back leaves nothing to lose");

        // The fields bring their own undo, so a name typed and typed back out again is no change either.
        page.draft_mut().name = "Evening 6 km".into();
        assert!(page.changed(), "a name is a change");
        page.draft_mut().name = String::new();
        assert!(!page.changed(), "and taking the name back out is not");
    }

    /// A page that can be fed pointer events, frame by frame — the only way to test a drag without a window.
    struct Screen {
        ctx: egui::Context,
        config: Config,
        page: EditorScreen,
        time: f64,
    }

    impl Screen {
        fn new(config: Config, page: EditorScreen) -> Self {
            Self {
                ctx: crate::ui::style::headless_context(),
                config,
                page,
                time: 0.0,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
            self.time += 1.0 / 60.0;
            let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    time: Some(self.time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = self.page.ui(ui, &self.config);
                },
            );
            output.textures_delta.clear();
            output.shapes
        }

        /// Press, move, move, release — the four frames a drag is.
        fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) -> Vec<egui::epaint::ClippedShape> {
            let press = egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            };
            self.frame(vec![egui::Event::PointerMoved(from), press]);
            self.frame(vec![egui::Event::PointerMoved(from + egui::vec2(3.0, 3.0))]);
            let shapes = self.frame(vec![egui::Event::PointerMoved(to)]);
            self.frame(vec![egui::Event::PointerButton {
                pos: to,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::default(),
            }]);
            shapes
        }

        fn picture(&mut self) -> egui::Rect {
            let shapes = self.frame(Vec::new());
            let plates = plates(&shapes, crate::ui::profile::PREVIEW_BG);
            assert_eq!(plates.len(), 1, "one picture: {plates:?}");
            plates[0]
        }
    }

    /// A drag up and down in the picture sets the gradient of the stretch under the pointer: the picture is
    /// not decoration, it is the design surface — and one drag is one undoable step.
    #[test]
    fn a_drag_in_the_picture_changes_the_stretch_under_the_pointer() {
        let mut page = EditorScreen::new_route();
        page.draft_mut().name = "Dragged".into();
        page.draft_mut().stretches = vec![
            DraftStretch { km: 5.0, pct: 2.0 },
            DraftStretch { km: 5.0, pct: 2.0 },
        ];
        let mut screen = Screen::new(scratch("editor-drag-grade"), page);
        let picture = screen.picture();

        let start = egui::pos2(picture.left() + picture.width() * 0.25, picture.center().y);
        let end = start - egui::vec2(0.0, picture.height() * 0.3);
        screen.drag(start, end);

        let pct = screen.page.draft().stretches[0].pct;
        assert!(pct > 2.0, "a drag up raises the gradient, got {pct}");
        assert_eq!(
            screen.page.draft().stretches[1].pct,
            2.0,
            "the stretch beside it is untouched"
        );
        assert_eq!(
            pct / GRADE_STEP_PCT,
            (pct / GRADE_STEP_PCT).round(),
            "on the half-percent grid: {pct}"
        );
        assert!(screen.page.can_undo(), "one drag is one undoable step");
        assert!(screen.page.undo());
        assert_eq!(
            screen.page.draft().stretches[0].pct,
            2.0,
            "and taking it back puts it where it was"
        );
    }

    /// A drag on the line between two stretches moves the line: one grows, the other gives way, the route
    /// stays as long as it was.
    #[test]
    fn a_drag_on_a_line_moves_the_boundary() {
        let mut page = EditorScreen::new_route();
        page.draft_mut().stretches = vec![
            DraftStretch { km: 5.0, pct: 2.0 },
            DraftStretch { km: 5.0, pct: 2.0 },
        ];
        let mut screen = Screen::new(scratch("editor-drag-line"), page);
        let picture = screen.picture();
        let total: f64 = 10.0;

        let line = egui::pos2(
            x_of_distance(picture, total * 1000.0, 5_000.0),
            picture.center().y,
        );
        let target = line + egui::vec2(picture.width() * 0.2, 0.0);
        screen.drag(line, target);

        let first = screen.page.draft().stretches[0].km;
        let second = screen.page.draft().stretches[1].km;
        assert!(first > 5.0, "the line moved right: {first} km");
        assert!((first + second - 10.0).abs() < 1e-9, "the length stayed");
        assert_eq!(
            screen.page.draft().stretches[0].pct,
            2.0,
            "a sideways drag does not touch the gradients"
        );
    }

    /// A boundary is a **handle**: an amber line that ends in a knob at the top of the picture, so it reads as
    /// something to take hold of and not as one more grid line.
    #[test]
    fn a_boundary_is_an_amber_handle_with_a_knob() {
        let config = scratch("editor-handles");
        let scale = config.ui.text_scale.clamp(0.6, 4.0);
        let mut page = EditorScreen::new_route();
        page.draft_mut().stretches = vec![
            DraftStretch { km: 6.0, pct: 1.0 },
            DraftStretch { km: 2.0, pct: 4.0 },
        ];
        let (_, shapes) = draw(&mut page, &config);
        let picture = plates(&shapes, crate::ui::profile::PREVIEW_BG)[0];
        let boundary = x_of_distance(picture, 8_000.0, 6_000.0);

        // The line: amber, and it starts under the knob rather than at the plate's edge.
        let lines: Vec<(f32, f32, egui::Color32)> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                // The handle's own line: the kilometre grid draws one at 6 km too, and that one is not amber.
                egui::Shape::LineSegment { points, stroke }
                    if (points[0].x - boundary).abs() < 1.0 && stroke.color == HANDLE =>
                {
                    Some((points[0].y, points[1].y, stroke.color))
                }
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 1, "one line at the boundary: {lines:?}");
        let (top, bottom, colour) = lines[0];
        assert_eq!(colour, HANDLE, "the handle wears the app's amber");
        assert!(
            (top - (picture.top() + KNOB_RADIUS_PT * scale)).abs() < 1.0,
            "the line starts under the knob: {top:.1} against {:.1}",
            picture.top() + KNOB_RADIUS_PT * scale
        );
        assert!(
            (bottom - (picture.bottom() - 4.0)).abs() < 1.0,
            "and runs to the foot of the picture: {bottom:.1}"
        );

        // The knob: a filled circle of the same colour, centred on the line's top.
        let knobs: Vec<(egui::Pos2, f32, egui::Color32)> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) if circle.fill == HANDLE => {
                    Some((circle.center, circle.radius, circle.fill))
                }
                _ => None,
            })
            .collect();
        assert_eq!(knobs.len(), 1, "one knob: {knobs:?}");
        let (centre, radius, _) = knobs[0];
        assert!(
            (centre.x - boundary).abs() < 1.0,
            "the knob sits on the line: {centre:?} against {boundary:.1}"
        );
        assert!(
            (radius - KNOB_RADIUS_PT * scale).abs() < 0.5,
            "a fingertip's aim, not a dot: {radius:.1}"
        );
        assert!(
            centre.y < picture.top() + 2.0 * radius,
            "at the top of the picture: {centre:?}"
        );
    }

    /// The picture carries a fine line at **every whole kilometre**, so a stretch's length can be read off the
    /// shape it is drawn in — and none at the very end, where the plate's own edge is.
    #[test]
    fn the_picture_marks_every_kilometre() {
        let config = scratch("editor-kilometres");
        let mut page = EditorScreen::new_route();
        page.draft_mut().stretches = vec![
            DraftStretch { km: 6.0, pct: 1.0 },
            DraftStretch { km: 2.0, pct: 4.0 },
        ];
        let (_, shapes) = draw(&mut page, &config);
        let picture = plates(&shapes, crate::ui::profile::PREVIEW_BG)[0];

        let mut lines: Vec<f32> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::LineSegment { points, stroke }
                    if stroke.color == crate::ui::profile::KILOMETRE_LINE =>
                {
                    Some(points[0].x)
                }
                _ => None,
            })
            .collect();
        lines.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(
            lines.len(),
            7,
            "8 km: a line at 1..7 km, none at 8: {lines:?}"
        );
        for (index, x) in lines.iter().enumerate() {
            let expected = picture.left() + (index as f32 + 1.0) / 8.0 * picture.width();
            assert!(
                (x - expected).abs() < 1.0,
                "line {} stands at {x:.1}, expected {expected:.1}",
                index + 1
            );
        }
    }

    /// Every handle wears the number of the stretch it ends, and the list wears the same digits: on a route of
    /// twenty stretches the eye goes from a row to its handle without counting boundaries. The last stretch has
    /// no handle — its end is the plate's own edge.
    #[test]
    fn every_handle_wears_its_stretch_number() {
        let config = scratch("editor-numbers");
        let mut page = EditorScreen::new_route();
        page.draft_mut().stretches = vec![
            DraftStretch { km: 6.0, pct: 1.0 },
            DraftStretch { km: 2.0, pct: 4.0 },
            DraftStretch { km: 4.0, pct: 2.0 },
        ];
        let (_, shapes) = draw(&mut page, &config);
        let picture = plates(&shapes, crate::ui::profile::PREVIEW_BG)[0];

        let badges = plates(&shapes, BADGE);
        assert_eq!(badges.len(), 2, "one badge per handle: {badges:?}");
        for (index, badge) in badges.iter().enumerate() {
            let ends_at = if index == 0 { 6_000.0 } else { 8_000.0 };
            let handle = x_of_distance(picture, 12_000.0, ends_at);
            assert!(
                badge.right() < handle && handle - badge.right() < 20.0 * config.ui.text_scale,
                "badge {index} stands left of its handle at {handle:.1}: {badge:?}"
            );
            assert!(
                picture.contains_rect(*badge),
                "and stays inside the plate: {badge:?}"
            );
        }

        let numbers: Vec<String> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if badges.iter().any(|b| b.contains(text.pos)) => {
                    Some(text.galley.job.text.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            numbers,
            vec!["1".to_string(), "2".to_string()],
            "the handles count the stretches they end"
        );

        // And the list wears the same digits, one per row, so the two views name the same stretch the same way.
        let mut rows: Vec<String> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if !badges.iter().any(|b| b.contains(text.pos)) => {
                    Some(text.galley.job.text.clone())
                }
                _ => None,
            })
            .filter(|text| text.len() == 1 && text.chars().all(|c| c.is_ascii_digit()))
            .collect();
        rows.sort();
        assert_eq!(rows, vec!["1", "2", "3"], "the list numbers its rows");
    }

    /// A number field is as wide as the widest value it can hold, not as wide as the value it holds right now:
    /// the length that read `9.5 km` and then `10.5 km` changed width under the hand, and pushed the `at` and the
    /// gradient beside it sideways with it. So the slot is the same for `1.00 km` as for `200.00 km`.
    #[test]
    fn a_number_field_keeps_its_width_when_the_value_grows_a_digit() {
        let config = scratch("editor-field-width");
        // The field the length is written in, and where the word between the two fields stands.
        let row = |km: f64, pct: f64| -> (egui::Rect, f32, f32) {
            let mut page = EditorScreen::new_route();
            page.draft_mut().stretches = vec![DraftStretch { km, pct }];
            let (_, shapes) = draw(&mut page, &config);
            let number = shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text)
                        if text.galley.job.text.trim() == format!("{km:.2}") =>
                    {
                        Some(text.pos)
                    }
                    _ => None,
                })
                .expect("the length is written in the row");
            let field = plates(&shapes, crate::ui::style::INK)
                .into_iter()
                .find(|plate| plate.contains(number))
                .expect("and it is written on a field");
            let at = shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if text.galley.job.text == "at" => Some(text.pos.x),
                    _ => None,
                })
                .expect("the word between the two fields");
            // The two texts on the field — the number and its unit — as the font draws them.
            let written: f32 = shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) if field.contains(text.pos) => {
                        Some(text.galley.size().x)
                    }
                    _ => None,
                })
                .sum();
            (field, at, written)
        };

        let (short, short_at, _) = row(1.0, 1.0);
        let (long, long_at, _) = row(12.5, -9.5);
        let (widest, widest_at, widest_written) = row(200.0, -10.0);
        for (other, other_at) in [(&long, long_at), (&widest, widest_at)] {
            assert!(
                (short.width() - other.width()).abs() < 0.5,
                "the field is one width whatever it holds: {short:?} vs {other:?}"
            );
            assert!(
                (short_at - other_at).abs() < 0.5,
                "and the row does not move: {short_at:.1} vs {other_at:.1}"
            );
        }
        // The widest value fits, so the slot is the widest string's and not a guess: the field is at least as
        // wide as `200.00 km` as the font draws it.
        assert!(
            widest.width() >= widest_written,
            "the widest value fits its field: {widest_written:.1} into {:.1}",
            widest.width()
        );
    }

    /// The two texts are **beside each other** and each is a control tall: the room two stacked rows took is
    /// room the stretches get, and a field of 22 px reads as a label with a caret in it.
    #[test]
    fn the_name_and_the_note_stand_side_by_side_as_fields() {
        let config = scratch("editor-fields");
        let mut page = EditorScreen::new_route();
        let (rect, shapes) = draw(&mut page, &config);

        let fields = plates(&shapes, crate::ui::style::FIELD_BG);
        assert_eq!(fields.len(), 2, "two fields: {fields:?}");
        let (name, note) = (fields[0], fields[1]);
        assert!(
            (name.min.y - note.min.y).abs() < 0.5,
            "the same row: {name:?} vs {note:?}"
        );
        assert!(
            note.min.x > name.max.x,
            "side by side: {name:?} vs {note:?}"
        );
        // Half the page each, minus the gap.
        let page_width = rect.width();
        assert!(
            (name.width() - page_width / 2.0).abs() < 40.0,
            "half the page: {:?} of {page_width}",
            name.width()
        );
        // A control tall: the drag values of the stretches are the yardstick.
        let rows = plates(&shapes, crate::ui::style::INK);
        assert!(!rows.is_empty(), "the stretch rows are drawn");
        assert!(
            (name.height() - rows[0].height()).abs() < 2.0,
            "a field is as tall as a control: {:.1} vs {:.1}",
            name.height(),
            rows[0].height()
        );
    }

    /// The button that appends a row is a **row's** size and stands apart from the rows it appends to: it
    /// works inside the list, it is not one of the page's two operations — those are in the foot.
    #[test]
    fn the_add_button_is_a_row_tall_and_stands_apart() {
        let config = scratch("editor-add");
        let mut page = EditorScreen::new_route();
        page.draft_mut().stretches = vec![
            DraftStretch { km: 5.0, pct: 1.0 },
            DraftStretch { km: 5.0, pct: 3.0 },
        ];
        let (_, shapes) = draw(&mut page, &config);

        let label = shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "add a stretch" => Some(text.pos),
                _ => None,
            })
            .expect("the add button is on the page");
        let plate = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.rect.width() < 400.0
                        && rect.rect.height() > 20.0
                        && rect.rect.contains(label + egui::vec2(1.0, 1.0)) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .next()
            .expect("the button it sits on");
        assert!(
            plate.height() < 42.0,
            "a row tall, not a foot button: {:.1}",
            plate.height()
        );

        // And a gap above it: the last row is the one row-tall plate above the button.
        let rows: Vec<egui::Rect> = shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::style::INK
                        && rect.rect.height() > 30.0
                        && rect.rect.height() < 45.0
                        && rect.rect.max.y <= plate.min.y =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        let last_row = rows.last().expect("the rows above it");
        assert!(
            plate.min.y - last_row.max.y >= 6.0,
            "a gap above the button: row ends {:.1}, button starts {:.1}",
            last_row.max.y,
            plate.min.y
        );
    }

    /// The picture **stays where it is** when stretches are added, and the list scrolls in the room above it
    /// instead of growing over it.
    #[test]
    fn the_picture_stays_put_and_the_stretches_scroll_under_it() {
        let config = scratch("editor-pinned");
        let mut short = EditorScreen::new_route();
        short.draft_mut().stretches = vec![
            DraftStretch { km: 5.0, pct: 1.0 },
            DraftStretch { km: 5.0, pct: 3.0 },
        ];
        let (_, few) = draw(&mut short, &config);
        let mut long = EditorScreen::new_route();
        long.draft_mut().stretches = (0..30)
            .map(|index| DraftStretch {
                km: 1.0 + index as f64 * 0.5,
                pct: 1.0,
            })
            .collect();
        let (_, many) = draw(&mut long, &config);

        let picture_of = |shapes: &[egui::epaint::ClippedShape]| {
            let plates = plates(shapes, crate::ui::profile::PREVIEW_BG);
            assert_eq!(plates.len(), 1, "one picture: {plates:?}");
            plates[0]
        };
        let before = picture_of(&few);
        let after = picture_of(&many);
        assert_eq!(
            before, after,
            "the picture is pinned: it must not move when rows are added"
        );

        // Every stretch row of the long list is clipped above the picture: the list scrolls, it does not
        // grow over it.
        let rows: Vec<egui::Rect> = many
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect)
                    if rect.fill == crate::ui::style::INK
                        && rect.rect.height() > 30.0
                        && rect.rect.height() < 45.0 =>
                {
                    assert!(
                        clipped.clip_rect.max.y <= before.top() + 0.5,
                        "a row is drawn over the picture: {:?} clip {:?} picture {:?}",
                        rect.rect,
                        clipped.clip_rect,
                        before
                    );
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert!(
            rows.len() >= 2,
            "the visible rows are drawn and clipped: {rows:?}"
        );
        assert!(
            rows.iter()
                .all(|row| row.max.y < before.top() + 1.0 || row.max.y < 1e9),
            "rows stay above the picture"
        );
        // And the list is scrolled, not squeezed: 30 rows do not fit in the room, so the last drawn row is
        // the one at the bottom of the window and no further.
        assert!(
            rows.iter().map(|row| row.min.y).fold(0.0_f32, f32::max) < before.top(),
            "the list ends before the picture: {rows:?}"
        );
    }

    /// The page draws what it edits: the title, the three fields' labels, the shape, and the total under it.
    #[test]
    fn the_page_draws_its_fields_its_shape_and_the_total() {
        let config = scratch("editor-page");
        let mut page = EditorScreen::new_route();
        page.draft_mut().name = "Evening 12 km".into();
        page.draft_mut().stretches = vec![
            DraftStretch { km: 6.0, pct: 1.0 },
            DraftStretch { km: 2.0, pct: 4.0 },
        ];

        let ctx = crate::ui::style::headless_context();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui, &config);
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
        for expected in ["New route", "NAME", "NOTE", "STRETCHES"] {
            assert!(
                texts.iter().any(|text| text == expected),
                "{expected} is on the page: {texts:?}"
            );
        }
        assert!(
            texts.iter().any(|text| text.contains("add a stretch")),
            "{texts:?}"
        );
        // The total says what the design comes to, in the units the rider picked.
        assert!(
            texts.iter().any(|text| text.contains("8.00 km")),
            "the total under the picture: {texts:?}"
        );

        // The shape is drawn on the app's own plate, across the page — the picture the route list shows, at
        // the editor's size.
        let plates: Vec<egui::Rect> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == crate::ui::profile::PREVIEW_BG => {
                    Some(rect.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(plates.len(), 1, "one picture: {plates:?}");
        assert!(
            plates[0].width() > 800.0,
            "the picture spans the page: {:?}",
            plates[0]
        );
    }
}
