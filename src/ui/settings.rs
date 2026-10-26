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
}

/// The page's state: the config as opened, the rider's edits, and what the last save said.
pub struct SettingsScreen {
    /// The rider's edits. Everything the page writes comes from here.
    draft: Config,
    /// What the file said when the page was opened: only differences from this are written.
    original: Config,
    path: PathBuf,
    status: Option<String>,
    /// How tall the foot of the page was last time it was drawn — the shared settle check
    /// ([`crate::ui::style::foot_panel`]) reads it.
    foot_height: f32,
}

impl SettingsScreen {
    pub fn new(config: &Config, path: &std::path::Path) -> Self {
        Self {
            draft: config.clone(),
            original: config.clone(),
            path: path.to_path_buf(),
            status: None,
            foot_height: 0.0,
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

        // Publishing the ride. The credentials are deliberately *not* here: this page never writes a
        // password, so there is nothing to diff.
        if now.mqtt.enabled != before.mqtt.enabled {
            out.push(("mqtt", "enabled", Setting::Bool(now.mqtt.enabled)));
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

        // Where routes come from.
        text(
            &mut out,
            "paths",
            "import_dir",
            &now.paths.import_dir,
            &before.paths.import_dir,
        );
        out
    }

    /// Write what changed, in place. `None` when there was nothing to write.
    pub fn save(&mut self) -> Option<String> {
        let values = self.changed();
        if values.is_empty() {
            self.status = Some("nothing changed - the file was left alone".into());
            return None;
        }
        match Config::set_values(&self.path, &values) {
            Ok(()) => {
                let what = values
                    .iter()
                    .map(|(section, key, _)| format!("{section}.{key}"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let line = format!("saved {what} in {}", self.path.display());
                println!("{line}");
                self.status = Some(line.clone());
                self.original = self.draft.clone();
                Some(line)
            }
            Err(err) => {
                let line = format!("could not save the settings: {err:#}");
                println!("{line}");
                self.status = Some(line.clone());
                Some(line)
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
        let scale = self.draft.ui.text_scale.clamp(0.6, 4.0);

        // The page's controls live in its foot, in the same corner as every other page's: what the page
        // does (save, import) beside the way back. Reserved **before** anything else is laid out, so it
        // is the scroll area above that gives way, not the corner that moves — the same shape the home
        // screen and a picker keep, through the same helper.
        let path = self.path.display().to_string();
        let (save, import, back) =
            crate::ui::style::foot_panel(ui, "settings-footnote", &mut self.foot_height, |ui| {
                foot(ui, &path, scale)
            });
        if save {
            self.save();
        }
        if back {
            action = SettingsAction::Back;
        }
        if import {
            action = SettingsAction::Import;
        }

        // The header is the page's name and nothing else: a control up here would be a second place a
        // page's actions live.
        ui.horizontal(|ui| {
            ui.label(RichText::new("Settings").size(TITLE_PT * scale).strong());
        });
        ui.add_space(crate::ui::style::TITLE_GAP_PT * scale);

        // The form is one centred block: the label column right-aligned against a fixed column
        // width, the control after it — which is what makes the second column read as one line down
        // the page, the way Bootstrap's horizontal form does it. Manual rows rather than an
        // `egui::Grid`, because the block's width has to be *known* to centre it and a grid sizes
        // itself to its widest cell.
        ui.spacing_mut().slider_width = FORM_SLIDER_W;
        egui::ScrollArea::vertical().show(ui, |ui| {
            let pad = ((ui.available_width() - FORM_W) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    section(ui, "RIDER", scale);
                    row(ui, "Weight", |ui| {
                        ui.add(
                            egui::Slider::new(&mut self.draft.rider.weight_kg, 40.0..=150.0)
                                .suffix(" kg"),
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

                    section(ui, "WHAT THE RIDE COSTS", scale);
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
                        ui.add(
                            egui::Slider::new(&mut self.draft.difficulty.scale, 0.5..=2.0)
                                .fixed_decimals(2),
                        );
                    });

                    section(ui, "DISPLAY", scale);
                    row(ui, "Units", |ui| {
                        for (label, name) in [("metric", "metric"), ("imperial", "imperial")] {
                            ui.selectable_value(&mut self.draft.ui.units, name.to_string(), label);
                        }
                    });
                    row(ui, "Text size", |ui| {
                        ui.add(
                            egui::Slider::new(&mut self.draft.ui.text_scale, 0.8..=3.0)
                                .fixed_decimals(2),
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

                    section(ui, "GEARING", scale);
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
                    row(ui, "Your bike", |ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.draft.shifting.bike_m)
                                .range(0.0..=10.0)
                                .speed(0.05)
                                .max_decimals(2),
                        );
                        help(ui, "m per crank turn, 0 = no hint", scale);
                    });

                    section(ui, "ROUTES", scale);
                    row(ui, "Import from", |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.draft.paths.import_dir)
                                .margin(crate::ui::style::field_margin(ui))
                                .desired_width(360.0)
                                .hint_text("~/Dokumente/GPX-Data"),
                        );
                    });
                    row(ui, "Import", |ui| {
                        help(
                            ui,
                            "the Import button in the foot (or i) copies what is new into the library",
                            scale,
                        );
                    });
                    section(ui, "MQTT (HOME ASSISTANT)", scale);
                    row(ui, "Publish", |ui| {
                        ui.selectable_value(&mut self.draft.mqtt.enabled, false, "off");
                        ui.selectable_value(&mut self.draft.mqtt.enabled, true, "on");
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
                    ui.add_space(10.0);
                });
            });
        });

        if let Some(status) = &self.status {
            ui.add_space(4.0);
            ui.label(RichText::new(status).size(14.0 * scale));
        } else if self.unsaved() {
            ui.add_space(4.0);
            ui.label(
                RichText::new("unsaved changes - s writes them, esc leaves them alone")
                    .size(14.0 * scale),
            );
        }
        action
    }
}

/// The page's foot: what the page does (save, import), the way out, and the small print about the file
/// it writes.
///
/// Drawn inside the shared [`crate::ui::style::foot_panel`], in the same corner as every other page's
/// controls, at the same size; the small print is smaller than everything else on purpose — it is the one
/// line a rider looks for once. The three bools are `true` when the rider pressed that button this frame.
fn foot(ui: &mut Ui, path: &str, scale: f32) -> (bool, bool, bool) {
    ui.add_space(6.0);
    let mut save = false;
    let mut import = false;
    let mut back = false;
    ui.horizontal(|ui| {
        // The page's own action on the left, where the eye starts reading and where the home screen keeps
        // its ride; what is about the *library* or about leaving at the right end — the same two ends as
        // on the home screen ("auf der Config-Seite die buttons auch links und rechts aufteilen"). In a
        // right-to-left layout the first widget is the rightmost, so the way out goes in first.
        save = crate::ui::style::action_button(ui, true, "Save (s)", scale);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            back = crate::ui::style::back_button(ui, "esc", scale);
            // What this page does to the library: copy the new route files in. It is here rather than on
            // the home screen, because it is done once — a rider who came to ride should not have to step
            // over the shelf every time.
            import = crate::ui::style::button(
                ui,
                crate::ui::style::Variant::Secondary,
                RichText::new("Import routes (i)").size(crate::ui::style::CONTROL_PT * scale),
            )
            .clicked();
        });
    });
    ui.add_space(4.0);
    crate::ui::style::status_line(
        ui,
        &format!("{path}  -  only what you change is written, in place"),
        scale,
    );
    (save, import, back)
}

/// A group heading on the page. The air around it comes from [`crate::ui::style::section_label`], which
/// every page uses — one number for every heading in the app, so the form's groups breathe like the home
/// screen's sections.
fn section(ui: &mut Ui, title: &str, scale: f32) {
    crate::ui::style::section_label(ui, title, scale);
}

/// The form's geometry. The label column, the gap and the control column make up a block of a *known*
/// width, because a centred block cannot be built out of an unknown one — an `egui::Grid` sizes itself
/// to its widest cell, and a row is placed by its own label column here instead.
const FORM_LABEL_W: f32 = 220.0;
const FORM_GAP: f32 = 16.0;
const FORM_CONTROL_W: f32 = 404.0;
const FORM_W: f32 = FORM_LABEL_W + FORM_GAP + FORM_CONTROL_W;
/// How wide a slider may get: the control column minus the room its own value box needs.
const FORM_SLIDER_W: f32 = 300.0;
/// The air between two rows.
const ROW_GAP: f32 = 6.0;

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

        let line = page.save().expect("a line about the save");
        assert!(line.contains("rider.weight_kg"), "{line}");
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
        let ctx = egui::Context::default();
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

    /// The page's foot is split the way the home screen's is — "auf der Config-Seite die buttons auch
    /// links und rechts aufteilen": what the page itself does (*Save*) on the left, and what belongs to the
    /// library or to leaving (*Import routes*, *Back*) at the right end. Read off the drawn text, so a
    /// button that wanders back to the left fails here.
    #[test]
    fn the_foot_is_split_left_and_right() {
        let (config, path) = scratch("foot-split");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = egui::Context::default();
        let width = 1200.0;
        let mut frame = || {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::pos2(0.0, 0.0),
                        egui::vec2(width, 900.0),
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
        assert!(
            at_x("Save (s)") < width * 0.3,
            "Save is the page's own action, on the left: {}",
            at_x("Save (s)")
        );
        assert!(
            at_x("Import routes (i)") > width * 0.55,
            "Import routes is about the library, at the right end: {}",
            at_x("Import routes (i)")
        );
        assert!(
            at_x("Back (esc)") > at_x("Import routes (i)"),
            "with the way out at its right, as on the home screen"
        );
    }

    /// The form is centred on the page and its labels are right-aligned against the control column —
    /// the two things asked for by eye ("die Labels/Werte mittig zur Seite platzieren"). Both are
    /// geometry, so both are checkable: every label ends on the same line, and the block travels with
    /// the window instead of hugging its left edge.
    #[test]
    fn the_form_is_centred_and_its_labels_are_right_aligned() {
        fn right_edges(width: f32) -> (f32, f32) {
            let (config, path) = scratch(&format!("form-{width:.0}"));
            let mut page = SettingsScreen::new(&config, &path);
            let ctx = egui::Context::default();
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
            let right = |wanted: &str| -> f32 {
                output
                    .shapes
                    .iter()
                    .find_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(text) if text.galley.text() == wanted => {
                            Some(text.pos.x + text.galley.size().x)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{wanted} was not drawn"))
            };
            (right("Bike"), right("Rolling resistance"))
        }

        let (narrow_bike, narrow_rolling) = right_edges(1200.0);
        let (wide_bike, _) = right_edges(1600.0);

        assert!(
            (narrow_bike - narrow_rolling).abs() < 1.5,
            "one label column: 'Bike' ends at {narrow_bike:.1}, 'Rolling resistance' at {narrow_rolling:.1}"
        );
        assert!(
            (wide_bike - narrow_bike - 200.0).abs() < 8.0,
            "the block is centred, so a window 400 px wider moves it 200 px: {narrow_bike:.1} -> {wide_bike:.1}"
        );
    }

    /// A control's explanation belongs on the control's *own* line, not on a line under it ("bitte in
    /// gleiche Zeile wie das Form-Feld"). Checkable as geometry: the note and its own label share a
    /// vertical centre.
    #[test]
    fn a_help_text_sits_on_the_line_of_its_own_field() {
        let (config, path) = scratch("form-help");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1200.0, 1100.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui);
            },
        );
        output.textures_delta.clear();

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
                .unwrap_or_else(|| panic!("{wanted} was not drawn"))
        };

        for (label, text) in [
            ("Max HR", "0 = from the birth date"),
            ("Trainer's wheel", "m per crank turn / gear ratio"),
            ("Your bike", "m per crank turn, 0 = no hint"),
        ] {
            let (field, note) = (centre_y(label), centre_y(text));
            assert!(
                (field - note).abs() < 8.0,
                "'{text}' is not on the line of '{label}': {note:.1} vs {field:.1}"
            );
        }
    }

    /// A text field is as tall as the controls beside it ("Born und import from ... bitte vom padding
    /// her so wie das weight-feld"). Bootstrap's `.form-control` is exactly its `.btn`'s height; egui's
    /// own four-by-two margin leaves a field a third shorter than the slider next to it.
    #[test]
    fn a_text_field_is_as_tall_as_the_controls_beside_it() {
        let (config, path) = scratch("form-fields");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1200.0, 1100.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui);
            },
        );
        output.textures_delta.clear();

        let control = crate::ui::style::ROOT_PT * crate::ui::style::CONTROL_HEIGHT_EM;
        // Both fields, told apart by their own widths: 150 px for the birth date, 360 for the import
        // directory. The fill says it is a field and not the outlined button of the same width.
        for width in [150.0, 360.0] {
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
                .unwrap_or_else(|| panic!("no field {width} px wide was drawn"));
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
        page.draft.paths.import_dir = "/tmp/gpx".into();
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
            21,
            "a field was added to the page without being added here: {written:?}"
        );
        page.save().expect("a line about the save");

        let text = std::fs::read_to_string(&path).expect("readable");
        let back: Config = toml::from_str(&text)
            .unwrap_or_else(|err| panic!("the file the page wrote does not parse: {err}\n{text}"));
        assert_eq!(
            back, page.draft,
            "the file has to give back exactly what the page showed"
        );
    }

    /// The group labels are white ("die Gruppen-labels ... in weiss"): they are the page's structure,
    /// not another field label, and in the weak grey they read as one.
    #[test]
    fn the_group_labels_are_white() {
        let (config, path) = scratch("form-sections");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1200.0, 1200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = page.ui(ui);
            },
        );
        output.textures_delta.clear();

        for title in [
            "RIDER",
            "WHAT THE RIDE COSTS",
            "DISPLAY",
            "GEARING",
            "ROUTES",
        ] {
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

    /// The page keeps its distance from the window's own edges ("noch ein Fenster-Padding für diese
    /// Ansicht"): nothing it draws comes closer than [`crate::ui::style::LEAST_PAD`] to an edge. Checked
    /// over every rectangle and every line of text it paints, so the header row is in it as much as the
    /// form. The helper itself is pinned in `ui::style`.
    #[test]
    fn nothing_is_drawn_closer_to_the_edge_than_the_window_padding() {
        use crate::ui::style::LEAST_PAD;

        let (config, path) = scratch("form-padding");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = egui::Context::default();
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

    /// The file's footnote is smaller than a label and sits in the bottom-left corner ("kleiner machen
    /// und links unten anzeigen"). Both are geometry, so both are read off the text that is drawn: its
    /// font size, its left edge and where it ends vertically.
    #[test]
    fn the_file_footnote_is_small_and_sits_at_the_bottom_left() {
        use crate::ui::style::{PAGE_PAD, ROOT_PT};

        let (config, path) = scratch("footnote");
        let mut page = SettingsScreen::new(&config, &path);
        let ctx = egui::Context::default();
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
        let (left, bottom, size) = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text)
                    if text
                        .galley
                        .text()
                        .contains("only what you change is written") =>
                {
                    Some((
                        text.pos.x,
                        text.pos.y + text.galley.size().y,
                        text.galley.job.sections[0].format.font_id.size,
                    ))
                }
                _ => None,
            })
            .expect("the footnote has to be drawn");

        let help = 12.0 * config.ui.text_scale.clamp(0.6, 4.0);
        assert!(
            size <= ROOT_PT,
            "no bigger than a form's label: {size} px against {ROOT_PT}"
        );
        assert!(
            size < help,
            "and smaller than every other small line on the page ({help} px), it is the footnote: {size}"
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
    }

    /// A page that was opened and left alone writes nothing at all — not even the file.
    #[test]
    fn a_page_nobody_touched_writes_nothing() {
        let (config, path) = scratch("untouched");
        let mut page = SettingsScreen::new(&config, &path);
        assert_eq!(page.save(), None);
        assert!(!path.exists(), "no file, because there was nothing to say");
        assert!(
            page.status
                .as_deref()
                .unwrap_or("")
                .contains("nothing changed"),
            "and the page says so: {:?}",
            page.status
        );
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
}
