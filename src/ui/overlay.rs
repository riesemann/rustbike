//! The compact HUD: the handful of numbers a rider glances at, in a small window that
//! can float over something else (a video, another app).
//!
//! Three capabilities are involved and none of them is the app's own doing on Wayland, so
//! the honest split looks like this:
//!
//! - **Transparent, borderless, small** — the app does ask for it
//!   ([`egui::ViewportCommand::Transparent`] and `Decorations`), and the compositor has to
//!   have compositing on. The window is *created* transparency-capable
//!   ([`crate::main`]'s viewport), because a Wayland surface's alpha cannot always be
//!   turned on after the fact.
//! - **Above other windows** — under Wayland `winit`'s `set_window_level` is an empty
//!   function body: the call succeeds and does nothing. What keeps the HUD on top is a
//!   **window rule of the desktop** (KDE: matched by the title `rustbike overlay`), which
//!   is why the title in this mode is its own.
//! - **Over a fullscreen video** — KWin gives a fullscreen window a layer *above* the
//!   "above" layer, so the HUD would be hidden behind it. The video has to run
//!   borderless/maximized instead (to the eye the same thing, one layer lower).
//!
//! The mouse can be let through to whatever is underneath (`[ui] overlay_passthrough`),
//! but that is **whole window, not per pixel**: with it on, the way back cannot be
//! clicked and the rider needs the keyboard (`T`). That is why it defaults to off, and
//! why the HUD always carries a visible way back to the full view.

use egui::Color32;

use crate::ride::RideState;
use crate::units::Units;

/// The plate the numbers sit on. A bare transparent window over a bright video is
/// unreadable, so the HUD paints its own dark, translucent backdrop.
const BACKDROP: Color32 = Color32::from_rgba_premultiplied(18, 18, 20, 210);
/// The speed, in the amber the telemetry bar emphasises with.
const SPEED_COLOR: Color32 = Color32::from_rgb(255, 205, 80);
/// The hairline that separates the plate from the video behind it.
const EDGE: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 40);

const SPEED_SIZE: f32 = 44.0;
const VALUE_SIZE: f32 = 18.0;
const LABEL_SIZE: f32 = 11.0;

/// What the HUD shows, gathered from the ride.
///
/// Every optional field is `Option` for the same reason the finish banner has a short
/// line for a ride without a chest strap: a value the ride does not report is *absent*,
/// not zero. `0 bpm` is a lie, and on a HUD it is a lie the rider would act on.
#[derive(Debug, Clone, PartialEq)]
pub struct Hud {
    pub state: RideState,
    /// The gear, when a shifter is connected.
    pub gear: Option<usize>,
    /// Ground per crank turn in that gear, when the config carries the trainer's implied
    /// wheel — the unit that says whether the ride matches the bike.
    pub metres_per_turn: Option<f64>,
    pub speed_kmh: f64,
    pub power_w: Option<u32>,
    pub cadence_rpm: Option<u32>,
    pub heart_rate_bpm: Option<u32>,
    pub elapsed_s: f64,
    pub distance_m: f64,
    /// The gradient that was sent to the trainer, in percent.
    pub grade_pct: f64,
    pub units: Units,
}

impl Hud {
    /// The big number, unit included (`19.2 km/h`).
    pub fn speed_text(&self) -> String {
        self.units.format_speed(self.speed_kmh)
    }

    /// The gear with the one figure that makes it comparable to a real bike:
    /// `13/24 - 7.1 m`. Without the wheel constant it is just the gear.
    pub fn gear_text(&self) -> String {
        match (self.gear, self.metres_per_turn) {
            (Some(gear), Some(per_turn)) => format!("{gear}/24 - {per_turn:.1} m"),
            (Some(gear), None) => format!("{gear}/24"),
            (None, _) => "-".to_owned(),
        }
    }

    /// The small cells beside the speed, in reading order: label and value. Only what the
    /// ride really reports, so a ride without a strap is one cell shorter instead of
    /// showing a heart rate of zero.
    pub fn cells(&self) -> Vec<(&'static str, String)> {
        let mut cells = vec![("Gear", self.gear_text())];
        if let Some(power) = self.power_w {
            cells.push(("Power", format!("{power} W")));
        }
        if let Some(cadence) = self.cadence_rpm {
            cells.push(("Cadence", format!("{cadence} rpm")));
        }
        if let Some(hr) = self.heart_rate_bpm {
            cells.push(("HR", format!("{hr} bpm")));
        }
        cells.push(("Time", Units::format_duration(self.elapsed_s)));
        cells.push(("Distance", self.units.format_distance(self.distance_m)));
        cells.push(("Grade", format!("{:+.1} %", self.grade_pct)));
        cells
    }
}

/// Draw the HUD into the whole window. Returns `true` when the rider asked for the full
/// view back — the small button in the corner is the escape hatch that has to exist,
/// because a click-through window cannot be left by clicking on it.
pub fn show(ui: &mut egui::Ui, hud: &Hud) -> bool {
    let mut leave = false;

    // The plate fills the window, margin and all.
    let plate = egui::Frame::new()
        .fill(BACKDROP)
        .stroke(egui::Stroke::new(1.0, EDGE))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(12, 8));

    let area = ui.available_rect_before_wrap();
    // The window has no title bar to grab, so the whole plate is the handle. Registered
    // *before* the way back below: a widget added later sits above it and keeps its click.
    let drag = ui.interact(area, ui.id().with("overlay-drag"), egui::Sense::drag());

    plate.show(ui, |ui| {
        ui.set_width(area.width() - 24.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::app::state_word(hud.state))
                    .size(15.0)
                    .color(crate::app::state_color(hud.state)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Full view").clicked() {
                    leave = true;
                }
            });
        });
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(hud.speed_text())
                .strong()
                .size(SPEED_SIZE)
                .color(SPEED_COLOR),
        );
        // The rest as one flowing line: it wraps where the window is narrow and stays one
        // line where it is wide, and the rider adds nothing to it.
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for (label, value) in hud.cells() {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(egui::RichText::new(label).weak().size(LABEL_SIZE));
                    ui.label(egui::RichText::new(value).strong().size(VALUE_SIZE));
                });
            }
        });
    });

    if drag.dragged() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    leave
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ride with a shifter, a power meter and a cadence sensor, and no chest strap.
    fn hud() -> Hud {
        Hud {
            state: RideState::Running,
            gear: Some(11),
            metres_per_turn: Some(6.04),
            speed_kmh: 21.4,
            power_w: Some(154),
            cadence_rpm: Some(72),
            heart_rate_bpm: None,
            elapsed_s: 754.0,
            distance_m: 4123.0,
            grade_pct: 1.2,
            units: Units::Metric,
        }
    }

    /// Every value the ride does not report is *absent*, and one that is reported is not
    /// rounded to nothing: a HUD is read at a glance, so "0 bpm" without a strap would be a
    /// lie the rider acts on.
    #[test]
    fn a_value_the_ride_does_not_report_is_absent() {
        let cells = hud().cells();
        assert!(
            !cells.iter().any(|(label, _)| *label == "HR"),
            "no strap, no heart rate: {cells:?}"
        );
        let with_strap = Hud {
            heart_rate_bpm: Some(141),
            ..hud()
        };
        assert!(
            with_strap
                .cells()
                .iter()
                .any(|(label, value)| *label == "HR" && value == "141 bpm")
        );
    }

    /// Without a shifter the gear reads as a dash, not as `0/24`.
    #[test]
    fn no_shifter_is_a_dash_not_a_zero() {
        let hud = Hud {
            gear: None,
            metres_per_turn: None,
            ..hud()
        };
        assert_eq!(hud.cells()[0], ("Gear", "-".to_owned()));
        assert_eq!(hud.gear_text(), "-");
    }

    /// The gear carries the figure that makes it comparable to a real bike (metres per crank
    /// turn), and falls back to the bare gear when the config has no wheel constant.
    #[test]
    fn the_gear_carries_metres_per_crank_turn() {
        assert_eq!(hud().gear_text(), "11/24 - 6.0 m");
        let without_wheel = Hud {
            metres_per_turn: None,
            ..hud()
        };
        assert_eq!(without_wheel.gear_text(), "11/24");
    }

    /// The big number is the ride's speed in the configured units.
    #[test]
    fn the_speed_reads_in_the_configured_units() {
        assert_eq!(hud().speed_text(), "21.4 km/h");
        let imperial = Hud {
            units: Units::Imperial,
            ..hud()
        };
        assert_eq!(imperial.speed_text(), "13.3 mph");
    }

    /// The cells keep one reading order: gear, the effort, the time, the ground covered, the
    /// gradient — so the HUD does not move under the rider's eyes mid-ride.
    #[test]
    fn the_cells_keep_their_reading_order() {
        let labels: Vec<&str> = hud().cells().iter().map(|(label, _)| *label).collect();
        assert_eq!(
            labels,
            ["Gear", "Power", "Cadence", "Time", "Distance", "Grade"]
        );
        let values: Vec<String> = hud().cells().into_iter().map(|(_, value)| value).collect();
        assert_eq!(
            values,
            [
                "11/24 - 6.0 m",
                "154 W",
                "72 rpm",
                "12:34",
                "4.12 km",
                "+1.2 %"
            ]
        );
    }

    /// The HUD draws through a bare `egui::Context` — no window, no GPU. What this pins is
    /// that the layout runs through and paints something: an empty `shapes` would be a HUD
    /// that silently shows nothing.
    #[test]
    fn the_hud_paints_something_without_a_window() {
        let ctx = egui::Context::default();
        let hud = hud();
        let mut asked_to_leave = true;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            asked_to_leave = show(ui, &hud);
        });
        assert!(!asked_to_leave, "nothing was clicked, so nothing was asked");
        assert!(
            !output.shapes.is_empty(),
            "the HUD has to paint its plate and its numbers"
        );
        // A window would upload these and free what it is done with; there is no window
        // here, and epaint asserts that a delta is dealt with before it is dropped.
        output.textures_delta.clear();
    }
}
