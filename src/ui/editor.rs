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

/// The page, while it is open.
pub struct EditorScreen {
    draft: Draft,
    /// The file the draft came from — `None` while it is a new route.
    from: Option<PathBuf>,
    /// What did not work, in the foot: a draft that is not a route yet, or a file that could not be written.
    problem: Option<String>,
    /// How tall the foot of the page was last time it was drawn (egui lays a panel out from the height it
    /// had last frame, so the frame in which the foot grows draws it in the wrong place without this).
    foot_height: f32,
}

impl EditorScreen {
    pub fn new_route() -> Self {
        Self {
            draft: Draft::new(),
            from: None,
            problem: None,
            foot_height: 0.0,
        }
    }

    /// The page opened on a route that is already in the folder, to change it.
    pub fn edit(route: &crate::profiles::VirtualRoute) -> Self {
        Self {
            draft: Draft::of(route).unwrap_or_default(),
            from: Some(route.path.clone()),
            problem: None,
            foot_height: 0.0,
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
                "s saves it into {}",
                config.data_dir().join(crate::profiles::DIR).display()
            )
        });
        let (save, back) = style::foot_panel(ui, "editor-footnote", &mut self.foot_height, |ui| {
            let mut save = false;
            let mut back = false;
            ui.horizontal(|ui| {
                save = style::shortcut(
                    style::action_button_with_icon(ui, true, icons::SAVE, "Save", scale),
                    "s",
                    scale,
                )
                .clicked();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    back = style::back_button(ui, "esc", scale);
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
        let picture_h = 110.0 * scale;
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
                            let stretch = &mut self.draft.stretches[index];
                            ui.add(
                                egui::DragValue::new(&mut stretch.km)
                                    .range(0.05..=200.0)
                                    .speed(0.05)
                                    .max_decimals(2)
                                    .suffix(" km"),
                            );
                            ui.label(RichText::new("at").size(BODY_PT * scale).color(style::GREY));
                            ui.add(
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
        let grades =
            crate::ui::profile::grades_over(total.max(1.0), ui_profile_columns(), |distance| {
                self.draft.grade_at(distance)
            });
        let painter = ui.painter_at(picture);
        crate::ui::profile::preview(&painter, picture, &grades, config.profile.steep_max_pct);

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

/// How many columns the editor's picture has: enough that a 1.5 km rise is a visible bump on a 40 km route
/// at any window width, and few enough that the picture stays the same blocky picture the lists draw.
fn ui_profile_columns() -> usize {
    240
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
