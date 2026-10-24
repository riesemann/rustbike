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

/// What the start screen wants the window to do next.
#[derive(Debug, Clone, PartialEq)]
pub enum StartAction {
    None,
    /// Close the window.
    Quit,
    /// Ride this file with this resistance.
    Ride(PathBuf, Resistance),
}

/// The start screen's state.
pub struct StartScreen {
    library: Library,
    selected: usize,
    /// The surfaces and their rolling resistance, as the config has them.
    surface: Surface,
    /// The surface chosen for this ride; starts at the config's.
    kind: SurfaceKind,
    difficulty: f64,
    /// What the last import (or a refused start) said — under the list, and in the
    /// terminal, where it survives the screen.
    status: Option<String>,
    import_dir: PathBuf,
    profile_cfg: ProfileConfig,
    /// The difficulty and surface the config starts with: what a choice made here is
    /// compared against before it is written back.
    configured_difficulty: f64,
    configured_kind: SurfaceKind,
    /// The config file a choice made by feel is written back to.
    config_path: PathBuf,
    scale: f32,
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
            selected: library.first_usable().unwrap_or(0),
            library,
            surface: config.surface,
            // `--surface` pins one for this run; otherwise the config's is preselected
            // and the screen is free to change it.
            kind: surface_override.unwrap_or(config.surface.kind),
            difficulty,
            status: None,
            import_dir: crate::config::expand_tilde(&config.paths.import_dir),
            profile_cfg: config.profile.clone(),
            configured_difficulty: difficulty,
            configured_kind: surface_override.unwrap_or(config.surface.kind),
            config_path: config_path.to_path_buf(),
            scale: config.ui.text_scale.clamp(0.6, 4.0),
        }
    }

    /// The surface this ride will be on.
    pub fn kind(&self) -> SurfaceKind {
        self.kind
    }

    /// Re-read the library (the ride view can come back here after a ride).
    pub fn reload(&mut self) {
        self.library = Library::load(&self.library.dir.clone(), &self.profile_cfg);
        self.selected = self.library.first_usable().unwrap_or(0);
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
    }

    /// Report a failure from the outside (a route that would not load).
    pub fn fail(&mut self, text: String) {
        self.say(format!("cannot ride it: {text}"));
    }

    /// The route the screen is pointing at.
    fn selected_path(&self) -> Option<PathBuf> {
        self.library
            .routes
            .get(self.selected)
            .map(|route| route.path.clone())
    }

    fn move_selection(&mut self, step: isize) {
        let count = self.library.routes.len();
        if count == 0 {
            return;
        }
        let next = (self.selected as isize + step).clamp(0, count as isize - 1);
        self.selected = next as usize;
    }

    /// The resistance the ride is about to start with, and the line that explains it.
    fn start(&mut self, path: PathBuf) -> StartAction {
        if let Some(route) = self.library.routes.get(self.selected)
            && route.error.is_some()
        {
            let name = route.name.clone();
            self.say(format!("cannot ride {name}: it is unreadable"));
            return StartAction::None;
        }
        let resistance = self.resistance();
        let line = self.choice_line();
        println!("{line}");
        let saved = self.save_feel();
        self.status = Some(match saved {
            Some(note) => format!("{line} - {note}"),
            None => line,
        });
        StartAction::Ride(path, resistance)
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
        self.selected = self.library.first_usable().unwrap_or(0);
        let line = summary.describe(&self.import_dir);
        self.say(line);
    }

    fn handle_keys(&mut self, ui: &Ui) -> StartAction {
        let mut action = StartAction::None;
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
            if (input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space))
                && let Some(path) = self.selected_path()
            {
                action = self.start(path);
            }
        });
        action
    }

    pub fn ui(&mut self, ui: &mut Ui) -> StartAction {
        // The window is created transparency-capable, because on Wayland a surface's alpha mode is
        // decided when the surface is made — and the compact HUD, which floats over a video, needs
        // it. So **every screen paints its own background**: the ride view gets its from its panels,
        // the HUD from its plate, and this one from here. A screen that painted nothing would float
        // over the desktop, which is exactly how this one was reported.
        ui.painter().rect_filled(
            ui.available_rect_before_wrap(),
            0.0,
            ui.visuals().panel_fill,
        );

        let mut action = self.handle_keys(ui);
        let scale = self.scale;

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

        // --- the routes ------------------------------------------------------
        ui.label(RichText::new("ROUTES").weak().size(13.0 * scale));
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
        let mut clicked: Option<usize> = None;
        for (index, route) in self.library.routes.iter().enumerate() {
            let line = match (&route.error, route.distance_m) {
                (Some(error), _) => format!("{}  -  unreadable: {error}", route.name),
                (None, Some(distance_m)) => format!(
                    "{}  -  {:.1} km, +{:.0} m, {} climb(s)",
                    route.name,
                    distance_m / 1000.0,
                    route.ascent_m.unwrap_or(0.0),
                    route.climbs
                ),
                (None, None) => format!("{}  -  no elevation data", route.name),
            };
            let mut text = RichText::new(line).size(18.0 * scale);
            if route.error.is_some() {
                text = text.color(Color32::from_rgb(235, 110, 110));
            }
            if ui.selectable_label(index == self.selected, text).clicked() {
                clicked = Some(index);
            }
        }
        if let Some(index) = clicked {
            self.selected = index;
        }

        ui.add_space(10.0 * scale);
        ui.separator();
        ui.add_space(8.0 * scale);

        // --- the surface -----------------------------------------------------
        ui.label(RichText::new("SURFACE").weak().size(13.0 * scale));
        ui.add_space(4.0);
        let mut picked: Option<SurfaceKind> = None;
        ui.horizontal(|ui| {
            for (index, kind) in SurfaceKind::ALL.iter().enumerate() {
                // The number is the key that picks it, so the number is on the button.
                let label = format!("{} {}", index + 1, kind.as_str());
                if ui
                    .selectable_label(*kind == self.kind, RichText::new(label).size(20.0 * scale))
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
        ui.horizontal(|ui| {
            start_clicked = ui
                .add_enabled(
                    self.selected_path().is_some(),
                    egui::Button::new(RichText::new("Ride (Enter)").size(18.0 * scale)),
                )
                .clicked();
            import_clicked = ui
                .button(RichText::new("Import (i)").size(18.0 * scale))
                .clicked();
        });
        if import_clicked {
            self.import();
        }
        // The button takes the same path as the key, so a file that cannot be read
        // says why instead of closing the screen.
        if start_clicked && let Some(path) = self.selected_path() {
            action = self.start(path);
        }

        ui.add_space(4.0);
        ui.label(
            RichText::new(
                "up/down choose   enter ride   1/2/3 surface   +/- difficulty   i import   esc quit",
            )
            .size(13.0 * scale)
            .weak(),
        );
        if let Some(status) = &self.status {
            ui.add_space(4.0);
            ui.label(RichText::new(status).size(14.0 * scale));
        }
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!(
                "library: {}   import: {}",
                self.library.dir.display(),
                self.import_dir.display()
            ))
            .size(12.0 * scale)
            .weak(),
        );

        action
    }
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

    /// The start screen paints the whole window in the panel colour. The window is
    /// transparency-capable (the HUD needs that on Wayland), so a screen that paints nothing lets
    /// the desktop through — the reported bug.
    #[test]
    fn the_start_screen_paints_an_opaque_background() {
        let (config, path, _library, _shelf) = scratch("background");
        let mut screen = StartScreen::new(&config, &path, None, None);
        let screen_rect =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));

        let ctx = egui::Context::default();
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
            "the start screen has to paint the window opaquely, or the desktop shows through"
        );
        output.textures_delta.clear();
    }

    /// The screen is empty until something is imported, import copies what is new, and
    /// the numbers come with it.
    #[test]
    fn importing_fills_the_screen_and_choosing_a_route_starts_it() {
        let (config, config_path, _library, shelf) = scratch("choose");
        std::fs::write(shelf.join("loop.gpx"), gpx("Loop")).unwrap();

        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert!(screen.library.is_empty(), "nothing is in the library yet");

        screen.import();
        assert_eq!(screen.library.routes.len(), 1);
        let entry = &screen.library.routes[0];
        assert_eq!(entry.name, "Loop");
        assert!(entry.distance_m.unwrap() > 2000.0);
        assert_eq!(screen.selected, 0);
        let status = screen.status.clone().expect("a line about the import");
        assert!(status.contains("imported 1 route(s): loop.gpx"), "{status}");

        // Enter: the ride starts on that file, with the surface's resistance.
        let action = screen.start(entry.path.clone());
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
        assert_eq!(screen.selected, 1, "the readable route is preselected");

        // Point it at the broken one and try to ride it.
        screen.selected = 0;
        assert!(screen.library.routes[0].error.is_some());
        let action = screen.start(screen.library.routes[0].path.clone());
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

        // Moving the selection wraps nowhere: the ends stay where they are.
        screen.move_selection(-1);
        assert_eq!(screen.selected, 0);
        screen.move_selection(1);
        assert_eq!(screen.selected, 1);
        screen.move_selection(1);
        assert_eq!(screen.selected, 1, "the last row is the last row");
    }

    /// Setting the difficulty or the surface "by feel" is written back to the config —
    /// and nothing is written when the rider left the screen's defaults alone.
    #[test]
    fn a_difficulty_set_by_hand_is_saved_and_left_alone_when_it_is_not() {
        let (config, config_path, library, _) = scratch("save-feel");
        std::fs::write(library.join("loop.gpx"), gpx("Loop")).unwrap();
        let mut screen = StartScreen::new(&config, &config_path, None, None);
        assert_eq!(screen.selected, 0);

        // Nothing touched: the screen must not write the config at all.
        let action = screen.start(screen.library.routes[0].path.clone());
        assert!(matches!(action, StartAction::Ride(_, _)));
        assert!(!config_path.exists(), "no file, no write");

        // Now tune it: harder, and on an mtb.
        screen.difficulty = 1.25;
        screen.kind = SurfaceKind::Mtb;
        let action = screen.start(screen.library.routes[0].path.clone());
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
        screen.start(screen.library.routes[0].path.clone());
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
