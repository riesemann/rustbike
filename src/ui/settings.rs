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

/// What the page wants the window to do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsAction {
    None,
    /// Back to the route list.
    Back,
    /// Quit (the same as on the route list).
    Quit,
}

/// The page's state: the config as opened, the rider's edits, and what the last save said.
pub struct SettingsScreen {
    /// The rider's edits. Everything the page writes comes from here.
    draft: Config,
    /// What the file said when the page was opened: only differences from this are written.
    original: Config,
    path: PathBuf,
    status: Option<String>,
}

impl SettingsScreen {
    pub fn new(config: &Config, path: &std::path::Path) -> Self {
        Self {
            draft: config.clone(),
            original: config.clone(),
            path: path.to_path_buf(),
            status: None,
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
        if now.ui.overlay_passthrough != before.ui.overlay_passthrough {
            out.push((
                "ui",
                "overlay_passthrough",
                Setting::Text(now.ui.overlay_passthrough.to_string()),
            ));
        }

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
        let mut action = SettingsAction::None;
        let scale = self.draft.ui.text_scale.clamp(0.6, 4.0);

        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Settings").size(32.0 * scale).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(RichText::new("Save (s)").size(18.0 * scale))
                    .clicked()
                {
                    self.save();
                }
                if ui
                    .button(RichText::new("Back (esc)").size(18.0 * scale))
                    .clicked()
                {
                    action = SettingsAction::Back;
                }
            });
        });
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!(
                "{}  -  only what you change is written, in place",
                self.path.display()
            ))
            .weak()
            .size(13.0 * scale),
        );

        egui::ScrollArea::vertical().show(ui, |ui| {
            section(ui, "RIDER", scale);
            egui::Grid::new("settings-rider")
                .num_columns(2)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Weight");
                    ui.add(
                        egui::Slider::new(&mut self.draft.rider.weight_kg, 40.0..=150.0)
                            .suffix(" kg"),
                    );
                    ui.end_row();
                    ui.label("Bike");
                    ui.add(
                        egui::Slider::new(&mut self.draft.rider.bike_weight_kg, 5.0..=25.0)
                            .suffix(" kg"),
                    );
                    ui.end_row();
                    ui.label("Born");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.draft.rider.birth_date)
                            .desired_width(120.0)
                            .hint_text("1985-01-01"),
                    );
                    ui.end_row();
                    ui.label("Max HR");
                    ui.add(
                        egui::DragValue::new(&mut self.draft.rider.hr_max)
                            .range(0..=220)
                            .speed(1.0),
                    );
                    ui.label(
                        RichText::new("0 = from the birth date")
                            .weak()
                            .size(12.0 * scale),
                    );
                    ui.end_row();
                });

            section(ui, "WHAT THE RIDE COSTS", scale);
            egui::Grid::new("settings-cost")
                .num_columns(2)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Rolling resistance");
                    ui.horizontal(|ui| {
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
                    ui.end_row();
                    ui.label("Difficulty");
                    ui.add(
                        egui::Slider::new(&mut self.draft.difficulty.scale, 0.5..=2.0)
                            .fixed_decimals(2),
                    );
                    ui.end_row();
                });

            section(ui, "DISPLAY", scale);
            egui::Grid::new("settings-display")
                .num_columns(2)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Units");
                    ui.horizontal(|ui| {
                        for (label, name) in [("metric", "metric"), ("imperial", "imperial")] {
                            ui.selectable_value(&mut self.draft.ui.units, name.to_string(), label);
                        }
                    });
                    ui.end_row();
                    ui.label("Text size");
                    ui.add(
                        egui::Slider::new(&mut self.draft.ui.text_scale, 0.8..=3.0)
                            .fixed_decimals(2),
                    );
                    ui.end_row();
                    ui.label("Compact HUD");
                    ui.horizontal(|ui| {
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
                        ui.checkbox(&mut self.draft.ui.overlay_passthrough, "mouse through");
                    });
                    ui.end_row();
                });

            section(ui, "GEARING", scale);
            egui::Grid::new("settings-gearing")
                .num_columns(2)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Start gear");
                    ui.add(egui::Slider::new(
                        &mut self.draft.shifting.default_gear,
                        1..=24,
                    ));
                    ui.end_row();
                    ui.label("Trainer's wheel");
                    ui.add(
                        egui::DragValue::new(&mut self.draft.shifting.wheel_m)
                            .range(0.0..=4.0)
                            .speed(0.01)
                            .max_decimals(2),
                    );
                    ui.label(
                        RichText::new("m per crank turn / gear ratio")
                            .weak()
                            .size(12.0 * scale),
                    );
                    ui.end_row();
                    ui.label("Your bike");
                    ui.add(
                        egui::DragValue::new(&mut self.draft.shifting.bike_m)
                            .range(0.0..=10.0)
                            .speed(0.05)
                            .max_decimals(2),
                    );
                    ui.label(
                        RichText::new("m per crank turn, 0 = no hint")
                            .weak()
                            .size(12.0 * scale),
                    );
                    ui.end_row();
                });

            section(ui, "ROUTES", scale);
            egui::Grid::new("settings-paths")
                .num_columns(2)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Import from");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.draft.paths.import_dir)
                            .desired_width(360.0)
                            .hint_text("~/Dokumente/GPX-Data"),
                    );
                    ui.end_row();
                });
            ui.add_space(10.0);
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

fn section(ui: &mut Ui, title: &str, scale: f32) {
    ui.add_space(12.0);
    ui.label(RichText::new(title).weak().size(13.0 * scale));
    ui.add_space(4.0);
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
