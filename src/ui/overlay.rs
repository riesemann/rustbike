//! The compact HUD: the handful of numbers a rider glances at, in a small window that
//! can float over something else (a video, another app).
//!
//! Three capabilities are involved and none of them is the app's own doing on Wayland, so
//! the honest split looks like this:
//!
//! - **Transparent, borderless, small** — the app does ask for it (the window is created
//!   transparency-capable in [`crate::main`] and switched by
//!   [`egui::ViewportCommand::Decorations`] and `InnerSize`), and the compositor has to
//!   have compositing on. The window is created that way because on Wayland a surface's
//!   alpha mode is decided when the surface is made, not later.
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

use egui::{Color32, Rect};

use crate::ride::RideState;
use crate::units::Units;

/// The plate the numbers sit on. A bare transparent window over a bright video is
/// unreadable, so the HUD paints its own dark, translucent backdrop.
const BACKDROP: Color32 = Color32::from_rgba_premultiplied(18, 18, 20, 210);
/// The speed, in the amber the telemetry bar emphasises with.
const SPEED_COLOR: Color32 = Color32::from_rgb(255, 205, 80);
/// The hairline that separates the plate from the video behind it.
const EDGE: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 40);

/// The drag handle's id and the latch's, as constants: a widget is only recognised as the
/// one being dragged while its id survives from one pass to the next, and the root `Ui`'s
/// own id is not this module's to depend on.
const DRAG_ID: &str = "rustbike-overlay-drag";
const DRAG_SENT_ID: &str = "rustbike-overlay-drag-sent";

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

/// The plate as grab handles: all of `area` except `hole`.
///
/// The window has no title bar, so the plate is what the rider grabs. Everything has to drag
/// — including a press that lands on a label, which egui counts as an interactive widget and
/// would otherwise keep for itself — while the way back keeps its own clicks. Hence: the
/// handle goes *over* the content (registered later) and is cut around the button.
fn handle_rects(area: Rect, hole: Rect) -> Vec<Rect> {
    if !area.intersects(hole) {
        return vec![area];
    }
    let hole = hole.intersect(area);
    let mut rects = Vec::new();
    // Above and below it, full width.
    if hole.min.y > area.min.y {
        rects.push(Rect::from_min_max(
            area.min,
            egui::pos2(area.max.x, hole.min.y),
        ));
    }
    if hole.max.y < area.max.y {
        rects.push(Rect::from_min_max(
            egui::pos2(area.min.x, hole.max.y),
            area.max,
        ));
    }
    // Its own band, left and right of it.
    let band = Rect::from_min_max(
        egui::pos2(area.min.x, hole.min.y),
        egui::pos2(area.max.x, hole.max.y),
    );
    if hole.min.x > band.min.x {
        rects.push(Rect::from_min_max(
            band.min,
            egui::pos2(hole.min.x, band.max.y),
        ));
    }
    if hole.max.x < band.max.x {
        rects.push(Rect::from_min_max(
            egui::pos2(hole.max.x, band.min.y),
            band.max,
        ));
    }
    rects
}

/// Draw the HUD into the whole window. Returns `true` when the rider asked for the full
/// view back — the small button in the corner is the escape hatch that has to exist,
/// because a click-through window cannot be left by clicking on it.
pub fn show(ui: &mut egui::Ui, hud: &Hud) -> bool {
    let mut leave = false;
    let area = ui.available_rect_before_wrap();
    // Where the way back ended up, so the drag handle can leave it alone.
    let mut way_back = Rect::NOTHING;

    // The plate fills the window, margin and all.
    let plate = egui::Frame::new()
        .fill(BACKDROP)
        .stroke(egui::Stroke::new(1.0, EDGE))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(12, 8));

    plate.show(ui, |ui| {
        ui.set_width(area.width() - 24.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(crate::app::state_word(hud.state))
                    .size(15.0)
                    .color(crate::app::state_color(hud.state)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let button = ui.small_button("Full view");
                way_back = button.rect;
                if button.clicked() {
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

    // The handles come *after* the plate: a widget registered later sits on top, and only then
    // does a press on the state word or on a cell drag the window instead of being swallowed
    // by that label.
    let grabbed = handle_rects(area, way_back)
        .into_iter()
        .enumerate()
        .any(|(index, rect)| {
            ui.interact(rect, egui::Id::new((DRAG_ID, index)), egui::Sense::drag())
                .drag_started()
        });

    // And the move goes to the compositor - **once per press**. `StartDrag` hands the pointer
    // to an interactive move (`xdg_toplevel.move`), and the compositor keeps it until the
    // button is released: asking again on every frame of the same drag re-grabs the pointer,
    // and the window ends up glued to the cursor with nothing able to put it down again. So
    // the latch holds one command until the pointer is really up (a compositor's grab can
    // swallow the release event).
    let latch = egui::Id::new(DRAG_SENT_ID);
    if !ui.input(|input| input.pointer.any_down()) {
        ui.ctx()
            .memory_mut(|memory| memory.data.insert_temp(latch, false));
    }
    let already_sent = ui
        .ctx()
        .memory(|memory| memory.data.get_temp::<bool>(latch).unwrap_or(false));
    if grabbed && !already_sent {
        ui.ctx()
            .memory_mut(|memory| memory.data.insert_temp(latch, true));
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

    /// The handles cover the plate and leave exactly the way back alone: none of them overlaps
    /// it (its clicks stay its own) and together they add up to the plate minus the button.
    #[test]
    fn the_handles_cover_everything_but_the_way_back() {
        let area = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(470.0, 170.0));
        let button = Rect::from_min_max(egui::pos2(380.0, 8.0), egui::pos2(460.0, 28.0));
        let handles = handle_rects(area, button);

        // Touching edges are fine (the bands around the button share them); an overlap with
        // area would swallow its clicks.
        assert!(
            handles
                .iter()
                .all(|handle| handle.intersect(button).area() == 0.0),
            "a handle would take the button's clicks: {handles:?}"
        );
        let covered: f32 = handles.iter().map(|handle| handle.area()).sum();
        assert!(
            (covered - (area.area() - button.area())).abs() < 1.0,
            "handles cover {covered}, expected {}",
            area.area() - button.area()
        );

        // No button drawn yet (or one outside the plate): the whole plate is one handle.
        assert_eq!(handle_rects(area, Rect::NOTHING), vec![area]);
    }

    /// One drag is one `StartDrag`, not one per frame — and a press on a label drags too.
    /// Both were bugs: a repeated `StartDrag` re-grabs the pointer and the window cannot be put
    /// down again, and a handle registered *before* the content is not hit where the text is.
    #[test]
    fn dragging_asks_the_compositor_once_per_press_and_from_anywhere_on_the_plate() {
        let ctx = egui::Context::default();
        let hud = hud();
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(470.0, 170.0));
        let button = |pressed: bool, at: egui::Pos2| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        let sent = std::cell::Cell::new(0usize);
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                assert!(!show(ui, &hud), "the way back was not clicked");
            });
            let asked = output
                .viewport_output
                .values()
                .flat_map(|viewport| viewport.commands.iter())
                .filter(|command| matches!(command, egui::ViewportCommand::StartDrag))
                .count();
            sent.set(sent.get() + asked);
            output.textures_delta.clear();
        };

        // A first pass with no input: egui hit-tests against the previous frame's widgets, so
        // the press has to have something to land on.
        frame(vec![]);
        // Pressed on the state word — a label, and exactly where a handle registered before the
        // content would fail to be hit.
        frame(vec![
            egui::Event::PointerMoved(egui::pos2(18.0, 16.0)),
            button(true, egui::pos2(18.0, 16.0)),
        ]);
        assert_eq!(sent.get(), 1, "the drag starts and asks once");
        // The same drag, still held: the window must not be handed over again.
        frame(vec![egui::Event::PointerMoved(egui::pos2(120.0, 16.0))]);
        frame(vec![egui::Event::PointerMoved(egui::pos2(260.0, 20.0))]);
        assert_eq!(sent.get(), 1, "the same drag stays one command");

        // Released, then a new drag: the latch has to re-arm.
        frame(vec![button(false, egui::pos2(260.0, 20.0))]);
        frame(vec![
            egui::Event::PointerMoved(egui::pos2(300.0, 120.0)),
            button(true, egui::pos2(300.0, 120.0)),
        ]);
        frame(vec![egui::Event::PointerMoved(egui::pos2(360.0, 140.0))]);
        assert_eq!(sent.get(), 2, "a second drag is a second move");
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
