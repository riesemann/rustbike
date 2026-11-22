//! The compact HUD: the handful of numbers a rider glances at, in a small window that can float
//! over something else (a video, another app).
//!
//! What it shows, in the rider's own order and in large type: speed, watts, cadence, heart rate,
//! time, distance, gear. All seven are big; there is no small line under them any more (the heart
//! rate used to sit there at a third of the size, where it is not read from a bike). The gradient
//! is deliberately still nowhere in the HUD — the number the app has is the grade it *sent to the
//! trainer*, surface offset included, so on a flat gravel route it reads as a climb (see
//! [`Hud::big_cells`]). The HUD's window is **resizable like any window**, and the seven rearrange
//! themselves when it is resized: as many side by side as fit, the rest on the next row, so nothing
//! runs off an edge.
//!
//! Three capabilities are involved and none of them is the app's own doing on Wayland, so the
//! honest split looks like this:
//!
//! - **Transparent, borderless, small** — the app does ask for it (the window is created
//!   transparency-capable in [`crate::main`] and switched by [`egui::ViewportCommand`]), and the
//!   compositor has to have compositing on. The window is created that way because on Wayland a
//!   surface's alpha mode is decided when the surface is made, not later.
//! - **Above other windows** — under Wayland `winit`'s `set_window_level` is an empty function
//!   body: the call succeeds and does nothing. What keeps the HUD on top is a **window rule of
//!   the desktop** (KDE: matched by the title `rustbike overlay`), which is why the title in this
//!   mode is its own.
//! - **Over a fullscreen video** — KWin gives a fullscreen window a layer *above* the "above"
//!   layer, so the HUD would be hidden behind it. The video has to run borderless/maximized
//!   instead (to the eye the same thing, one layer lower).
//!
//! The mouse can be let through to whatever is underneath (`[ui] overlay_passthrough`), but that
//! is **whole window, not per pixel**: with it on, the way back cannot be clicked and the rider
//! needs the keyboard (`T`). That is why it defaults to off, and why the HUD always carries a
//! visible way back to the full view.

use egui::{Color32, Rect};

use crate::ride::RideState;
use crate::units::Units;

/// The plate the numbers sit on. A bare transparent window over a bright video is unreadable, so
/// the HUD paints its own dark, translucent backdrop — translucent enough that the video is still
/// there behind it, opaque enough that the numbers win against it.
const BACKDROP: Color32 = Color32::from_rgba_premultiplied(18, 18, 20, 165);
/// The speed, in the app's amber — the one yellow, not a second tone of it.
const SPEED_COLOR: Color32 = crate::ui::style::AMBER;
/// The label above each number. Brighter than egui's `weak()` text: that grey is meant for a window
/// one is sitting in front of, and it disappears on a plate floating over a bright video.
const LABEL_COLOR: Color32 = Color32::from_rgb(205, 205, 212);
/// The margin the numbers keep from the plate's edge.
const MARGIN: egui::Vec2 = egui::vec2(12.0, 6.0);
/// The gap between the status line and the numbers: they sit clearly below it instead of hugging it,
/// and the plate pays for that with 6 px of margin, not 18 px of air — the labels being large and
/// struck twice does the separating on its own.
const NUMBERS_GAP: f32 = 6.0;

/// The drag handle's id and the latch's, as constants: a widget is only recognised as the one
/// being dragged while its id survives from one pass to the next, and the root `Ui`'s own id is
/// not this module's to depend on.
const DRAG_ID: &str = "rustbike-overlay-drag";
const DRAG_SENT_ID: &str = "rustbike-overlay-drag-sent";

/// The numbers the HUD is built around.
pub const BIG_CELLS: usize = 7;
/// The smallest the HUD may be dragged to. **The width is what decides how many rows the numbers
/// need**, so the minimum is the narrowest window that still lays all seven out in two rows: four
/// cells at [`MIN_CELL_W`] plus their gaps (390 px) and the plate's own margin. A narrower window
/// would need a third row and with it a minimum height no rider wants on a HUD that floats over a
/// video. Pinned by `the_smallest_hud_holds_every_number_and_the_strip`.
pub const MIN_W: f32 = 414.0;
/// The smallest HUD the rider can drag the window to — the two rows the seven numbers take at
/// [`MIN_W`], and a strip of profile under them that is still a strip. A window that could not hold
/// the strip would leave the rider with the progress line missing and no reason why.
///
/// Measured at [`MIN_W`] (a probe that drew the plate at growing heights and read back where the
/// strip appeared): the two rows of numbers end **172 px** down — state line to 23.5, the first row
/// from 29.5, 62 px per cell and 10 px between the rows — and the strip's own least
/// ([`STRIP_LEAST_H`]) needs **204**. 210 is that with a couple of px of air. It is the *pair* of
/// constants that carries the promise: a narrower window needs a third row, a shorter one loses the
/// strip. Pinned by `the_smallest_hud_holds_every_number_and_the_strip`.
pub const MIN_H: f32 = 210.0;
/// The progress strip under the numbers: the air above it, and the room it takes — whatever is left, within
/// these two ends. Taller than this and it stops being a glance and starts being the ride view.
const STRIP_GAP: f32 = 6.0;
const STRIP_LEAST_H: f32 = 14.0;
const STRIP_MOST_H: f32 = 90.0;
/// The hair a sized-to-fit row is left short of the width it was measured against.
///
/// The cells are laid out to *exactly* fill the row (`(available - gaps) / n`), and a wrapped row
/// breaks as soon as an item does not fit — which a float sum that lands on the available width
/// does, half the time: measured, all seven were sized to fill 852 px and the seventh still went to
/// the next row. Half a pixel short is invisible and decides it.
const ROW_SLACK: f32 = 0.5;

/// The narrowest a cell may get before the row breaks instead of squeezing: below this the
/// numbers start to collide, and a second row is the better answer. It is a floor on the width a
/// cell **keeps**, measured (see `the_big_numbers_do_not_overlap`), which is why the gaps between
/// the cells are part of the fit ([`cells_per_row`]) and not handed out of the cell's share.
const MIN_CELL_W: f32 = 90.0;
const CELL_GAP: f32 = 10.0;
/// Room for a cell's label, its number and — in the gear's case — a third small line.
const CELL_H: f32 = 62.0;

const VALUE_SIZE: f32 = 32.0;
const LABEL_SIZE: f32 = 18.0;
const NOTE_SIZE: f32 = 10.0;
/// How far the second strike of a label sits from the first. egui has no font weight —
/// `TextFormat` carries a size and a family and nothing else (`epaint-0.36.2/src/text/fonts.rs:27`,
/// *"TODO(emilk): weight (bold), italics, …"*) — and the bundled fonts are regular and light only. So
/// a label is struck **twice**, the second time a fraction of a pixel to the right: at this size that
/// is the difference between a hairline and something to read from the bike. A real bold font would be
/// the better answer; it would also mean shipping one.
const BOLD_OFFSET: f32 = 0.7;
const STATE_SIZE: f32 = 15.0;

/// One of the seven big cells: label, number, and (for the gear) a small third line.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub label: &'static str,
    pub value: String,
    /// Painted in the app's emphasis colour. The speed, because that is where the eye goes.
    pub emphasise: bool,
    /// A smaller line under the value — the gear's metres per crank turn.
    pub note: Option<String>,
}

/// What the HUD's strip under the numbers is drawn from: the ride's own profile, how steep its colours may get,
/// and where the rider is on it.
pub struct ProfileStrip<'a> {
    pub profile: &'a crate::route::profile::ElevationProfile,
    pub steep_max_pct: f64,
    /// Where the rider is and where the reference ride is, on the strip's own line: the playhead and the
    /// ring, so the HUD answers "how far ahead am I" in the same picture as the full view.
    pub marks: crate::ui::profile::Marks,
    /// The same choice the ride view's panel makes: a route from a file is a place, so the strip draws its
    /// elevation; a built-in session is defined by its stretches, so it draws the gradient on the fixed axis.
    pub view: crate::ui::profile::View,
}

/// What the HUD shows, gathered from the ride.
///
/// Every optional field is `Option` for the same reason the finish banner has a short line for a
/// ride without a chest strap: a value the ride does not report is *absent*, not zero. `0 bpm` is
/// a lie, and on a HUD it is a lie the rider would act on. The five big cells keep their place
/// either way (with a dash), because a hole in the middle of the row would move the numbers the
/// rider is reading.
#[derive(Debug, Clone, PartialEq)]
pub struct Hud {
    pub state: RideState,
    /// The gear, when a shifter is connected.
    pub gear: Option<usize>,
    /// Ground per crank turn in that gear, when the config carries the trainer's implied wheel —
    /// the unit that says whether the ride matches the bike. It rides along in the gear cell,
    /// small, so the calibration is never more than a glance away.
    pub metres_per_turn: Option<f64>,
    pub speed_kmh: f64,
    pub power_w: Option<u32>,
    pub cadence_rpm: Option<u32>,
    pub heart_rate_bpm: Option<u32>,
    pub elapsed_s: f64,
    pub distance_m: f64,
    pub units: Units,
}

impl Hud {
    /// The seven the HUD is built around, in the rider's order: speed, watts, cadence, heart rate,
    /// time, distance, gear.
    ///
    /// The unit is the *label* and the number is the value, because "21.4 km/h" at this size is
    /// too wide for a cell and the unit does not change while riding. The gradient is deliberately
    /// **not** here and not anywhere else in the HUD either: the number the app has is the grade it
    /// *sent to the trainer* — the route's gradient after the surface's constant offset (gravel is
    /// +1.2 %) — so on a flat route in gravel it reads "+1.2 %", which is a lie the moment it is
    /// read as "the route's gradient", which is what a gradient next to a video is read as. The
    /// value did not stop existing: the full view's `Grade` cell in the telemetry row still carries
    /// it, where there is room to know what it is, and the log says it too.
    pub fn big_cells(&self) -> [Cell; BIG_CELLS] {
        [
            cell(
                self.units.speed_unit(),
                format!("{:.1}", self.units.speed(self.speed_kmh)),
            )
            .emphasised(),
            cell(
                "W",
                self.power_w
                    .map(|power| power.to_string())
                    .unwrap_or_else(|| "-".into()),
            ),
            cell(
                "rpm",
                self.cadence_rpm
                    .map(|cadence| cadence.to_string())
                    .unwrap_or_else(|| "-".into()),
            ),
            // Beside the watts and the cadence: what the rider's own body is doing about them.
            cell(
                "bpm",
                self.heart_rate_bpm
                    .map(|heart_rate| heart_rate.to_string())
                    .unwrap_or_else(|| "-".into()),
            ),
            cell("Time", Units::format_duration(self.elapsed_s)),
            cell(
                self.units.distance_unit(),
                format!("{:.2}", self.units.distance(self.distance_m)),
            ),
            // The gear's unit rides in the note *under* the value (`6.0 m/turn`), so the label stays one word:
            // "Gear - m/turn" above "6.0 m/turn" said the same thing twice, and the rider asked for the unit
            // out of the label.
            cell(
                "Gear",
                self.gear
                    .map(|gear| format!("{gear}/24"))
                    .unwrap_or_else(|| "-".into()),
            )
            .with_note(self.gear_note()),
        ]
    }

    /// The metres per crank turn, printed under the gear's *value*: `6.0 m/turn` — the gear's unit lives here
    /// and not in the label.
    fn gear_note(&self) -> Option<String> {
        self.metres_per_turn
            .map(|per_turn| format!("{per_turn:.1} m/turn"))
    }
}

/// Whether a cell's value is one the ride really reports.
///
/// A value the ride does not report is *absent*, not zero: `0 bpm` is a lie, and on a HUD it is a
/// lie the rider would act on. But the seven cells keep their place either way (with a dash),
/// because a hole in the middle of the row would move the numbers the rider is reading.
pub fn reports_value(cell: &Cell) -> bool {
    cell.value != "-"
}

fn cell(label: &'static str, value: String) -> Cell {
    Cell {
        label,
        value,
        emphasise: false,
        note: None,
    }
}

impl Cell {
    fn emphasised(mut self) -> Self {
        self.emphasise = true;
        self
    }

    fn with_note(mut self, note: Option<String>) -> Self {
        self.note = note;
        self
    }
}

/// One line of a cell — its label, its number, or the small note under the number — drawn centred
/// in the cell, and struck twice when it is the label.
///
/// Painted by hand for two reasons. egui has no font weight ([`BOLD_OFFSET`]), and — the reason this
/// is not a `ui.label` — **`Label` does not centre text in a centred layout**: for `Align::Center` it
/// puts the galley at `rect.center_top()` (`egui-0.36.2/src/widgets/label.rs:250`), so the text starts
/// at the *middle* of the widget instead of being centred in it. Every cell's label and number used
/// to begin at the same point, half a cell to the right, which is why the gear ran past the plate's
/// right edge. Allocating the space through the layout and drawing into the rect it hands back is
/// what puts a number under the middle of its label.
fn cell_line(ui: &mut egui::Ui, text: &str, size: f32, color: Color32, bold: bool) {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(size), color);
    let (_, rect) = ui.allocate_space(galley.size());
    let painter = ui.painter();
    painter.galley(rect.min, galley.clone(), color);
    if bold {
        painter.galley(rect.min + egui::vec2(BOLD_OFFSET, 0.0), galley, color);
    }
}

/// How many of the seven fit side by side in a window this wide.
///
/// The HUD is resizable, so the row has to **break** rather than run off the right edge: as many
/// cells as the width holds at [`MIN_CELL_W`], never more than there are, never fewer than one.
///
/// The gaps count: a cell does not keep `available / n` but `(available - gaps) / n`, so a fit
/// computed without them hands out slightly less than it promised. At six cells the difference was
/// 8 px and the numbers still fitted; at seven it is the difference between a row and an overlap.
fn cells_per_row(available: f32, min_cell: f32) -> usize {
    if !available.is_finite() || min_cell <= 0.0 {
        return 1;
    }
    let with_gap = min_cell + CELL_GAP;
    (((available + CELL_GAP) / with_gap).floor() as usize).clamp(1, BIG_CELLS)
}

/// Whether the window size seen this frame is the **rider resizing** the HUD, rather than our own
/// request taking effect.
///
/// Both halves are needed. A size that is still the one this mode asked for is ours; and a size
/// that changed since the previous frame is still moving (a drag in progress, or the compositor
/// answering us), so it is not a decision yet. What is left — different from ours, and holding
/// still — is the rider's.
pub(crate) fn rider_resized(
    current: egui::Vec2,
    asked: egui::Vec2,
    last_frame: Option<egui::Vec2>,
) -> bool {
    last_frame.is_some_and(|last| (last - current).length() < 1.0)
        && (current - asked).length() > 1.0
}

/// The plate as grab handles: all of `area` except `hole`.
///
/// The window has no title bar, so the plate is what the rider grabs. Everything has to drag —
/// including a press that lands on a label, which egui counts as an interactive widget and would
/// otherwise keep for itself — while the way back keeps its own clicks. Hence: the handle goes
/// *over* the content (registered later) and is cut around the button.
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

/// Draw the HUD into the whole window. Returns `true` when the rider asked for the full view
/// back — the small button in the corner is the escape hatch that has to exist, because a
/// click-through window cannot be left by clicking on it.
///
/// What the HUD's strip under the numbers shows: the ride's own profile, or the workout it is riding.
///
/// One enum rather than two arguments, because the HUD draws **one** strip and the ride has **one** thing
/// to say about what is ahead of it: a route says it with a gradient, a workout with a load.
pub enum ProgressStrip<'a> {
    Route(ProfileStrip<'a>),
    Workout(crate::ui::workout::Strip<'a>),
}

/// `strip` is the progress line under the numbers; `None` draws a HUD of numbers only.
pub fn show(ui: &mut egui::Ui, hud: &Hud, strip: Option<&ProgressStrip>) -> bool {
    let mut leave = false;
    // The plate **is** the window: painted here instead of by a `Frame`, because a frame takes its
    // size from its content — and then the plate ends above the window's bottom edge (leaving a
    // band of nothing under it) and leans over the right one. A plain rectangle: no corner radius
    // and no border, because a white rounded outline around a translucent plate is a frame the HUD
    // does not need.
    let plate = ui.available_rect_before_wrap();
    let painter = ui.painter().clone();
    painter.rect_filled(plate, 0.0, BACKDROP);

    // Where the way back ended up, so the drag handle can leave it alone.
    let mut way_back = Rect::NOTHING;
    let cells = hud.big_cells();
    // The two colours the theme would give a label: the number is the strong one, the small note
    // under it the weak one — the same pair `ui.label(…strong())` / `ui.label(…weak())` asks for.
    let strong = ui.visuals().strong_text_color();
    let weak = ui.visuals().weak_text_color();

    ui.scope_builder(
        egui::UiBuilder::new().max_rect(plate.shrink2(MARGIN)),
        |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(crate::app::state_word(hud.state))
                            .size(STATE_SIZE)
                            .color(crate::app::state_color(hud.state)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = crate::ui::style::plain_with_icon(
                            ui,
                            crate::ui::icons::FULL_VIEW,
                            "Full view",
                        );
                        way_back = button.rect;
                        if button.clicked() {
                            leave = true;
                        }
                    });
                });
                ui.add_space(NUMBERS_GAP);

                // The six across the window — as many side by side as this window holds, the rest
                // on the row below. Resizing the HUD re-arranges them instead of clipping them,
                // which is the whole point of a window the rider can size.
                let available = ui.available_width();
                let per_row = cells_per_row(available, MIN_CELL_W);
                let cell_w = ((available - CELL_GAP * (per_row as f32 - 1.0)) / per_row as f32
                    - ROW_SLACK)
                    .max(48.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = CELL_GAP;
                    for cell in &cells {
                        ui.allocate_ui_with_layout(
                            egui::vec2(cell_w, CELL_H),
                            egui::Layout::top_down(egui::Align::Center),
                            |ui| {
                                let value_color = if cell.emphasise { SPEED_COLOR } else { strong };
                                cell_line(ui, cell.label, LABEL_SIZE, LABEL_COLOR, true);
                                cell_line(ui, &cell.value, VALUE_SIZE, value_color, false);
                                if let Some(note) = &cell.note {
                                    cell_line(ui, note, NOTE_SIZE, weak, false);
                                }
                            },
                        );
                    }
                });

                // The progress line, under the numbers: the ride's own profile with a marker where the rider is
                // — or, on a workout ride, the load the session prescribes with the rider's own line over it.
                // It takes whatever room the window has left, so a HUD the rider has dragged small shows a thin
                // strip rather than none — and the mode's own minimum is what keeps it worth looking at.
                if let Some(strip) = strip {
                    let room = ui.available_height() - STRIP_GAP;
                    if room >= STRIP_LEAST_H {
                        ui.add_space(STRIP_GAP);
                        let height = room.min(STRIP_MOST_H);
                        match strip {
                            ProgressStrip::Route(route) => crate::ui::profile::strip(
                                ui,
                                route.profile,
                                route.steep_max_pct,
                                route.marks,
                                route.view,
                                height,
                            ),
                            ProgressStrip::Workout(workout) => {
                                crate::ui::workout::small(ui, workout, height)
                            }
                        }
                    }
                }
            });
        },
    );

    // The handles come *after* the plate's content: a widget registered later sits on top, and
    // only then does a press on a number drag the window instead of being swallowed by the label
    // it is drawn on.
    //
    // The hand-over is asked for in the frame of the **press**, not when egui calls it a drag: an
    // interactive move carries the serial of the input event that triggered it, and the compositor takes
    // that event to be the press. Waiting for `drag_started` means the pointer has already moved, the
    // request arrives with a motion's serial, and the window is never handed over — a press that does not
    // move (a plain click on the plate) opens a move the release closes again, which costs nothing.
    let grabbed = handle_rects(plate, way_back)
        .into_iter()
        .enumerate()
        .any(|(index, rect)| {
            ui.interact(rect, egui::Id::new((DRAG_ID, index)), egui::Sense::drag())
                .is_pointer_button_down_on()
        });

    // And the move goes to the compositor - **once per press**. `StartDrag` hands the pointer to
    // an interactive move (`xdg_toplevel.move`), and the compositor keeps it until the button is
    // released: asking again on every frame of the same drag re-grabs the pointer, and the window
    // ends up glued to the cursor with nothing able to put it down again. So the latch holds one
    // command until the pointer is really up (a compositor's grab can swallow the release event).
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
            units: Units::Metric,
        }
    }

    fn nothing_reported() -> Hud {
        Hud {
            gear: None,
            metres_per_turn: None,
            power_w: None,
            cadence_rpm: None,
            heart_rate_bpm: None,
            ..hud()
        }
    }

    /// A frame of the HUD, drawn through a bare `egui::Context` — no window, no GPU.
    fn draw(hud: &Hud, size: egui::Vec2) -> egui::FullOutput {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), size)),
                ..Default::default()
            },
            |ui| {
                assert!(!show(ui, hud, None), "the way back was not clicked");
            },
        );
        output.textures_delta.clear();
        output
    }

    /// Whether a text shape is one of the big numbers rather than a label or a small line: its glyphs
    /// are taller than the value's own font size, which no other line on the plate reaches. The
    /// threshold used to be a bare 20 px, which the labels outgrew the moment they were made larger.
    fn is_number(text: &egui::epaint::TextShape) -> bool {
        text.galley.size().y > VALUE_SIZE
    }

    /// The rows the *big numbers* are on: their y positions, told apart from the small text by the
    /// height of their glyphs. One row means the seven sit side by side.
    fn number_rows(output: &egui::FullOutput) -> usize {
        let mut rows: Vec<f32> = Vec::new();
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape
                && is_number(text)
                && !rows.iter().any(|y| (y - text.pos.y).abs() < 2.0)
            {
                rows.push(text.pos.y);
            }
        }
        rows.len()
    }

    /// The seven the HUD is built around keep their place with a dash when the ride reports
    /// nothing — a hole in the row would move the numbers the rider is reading. A value that does
    /// not exist is a dash and never a zero: `0 bpm` is a lie the rider would act on.
    #[test]
    fn a_missing_value_is_a_dash_and_keeps_its_cell() {
        let empty = nothing_reported();
        let cells = empty.big_cells();
        assert_eq!(cells[1].value, "-", "watts without a session");
        assert_eq!(cells[2].value, "-", "cadence without a session");
        assert_eq!(cells[3].value, "-", "a heart rate without a strap");
        assert_eq!(cells[6].value, "-", "gear without a shifter");
        let missing: Vec<&str> = cells
            .iter()
            .filter(|cell| !reports_value(cell))
            .map(|cell| cell.label)
            .collect();
        assert_eq!(missing, ["W", "rpm", "bpm", "Gear"]);
    }

    /// The big row reads speed, watts, cadence, heart rate, time, distance, gear — in that order,
    /// the unit as the label and the number as the value, and only the speed emphasised.
    #[test]
    fn the_big_row_keeps_the_rider_s_order_and_units() {
        let cells = hud().big_cells();
        let labels: Vec<&str> = cells.iter().map(|cell| cell.label).collect();
        assert_eq!(labels, ["km/h", "W", "rpm", "bpm", "Time", "km", "Gear"]);
        let values: Vec<&str> = cells.iter().map(|cell| cell.value.as_str()).collect();
        assert_eq!(values, ["21.4", "154", "72", "-", "12:34", "4.12", "11/24"]);
        let emphasised: Vec<bool> = cells.iter().map(|cell| cell.emphasise).collect();
        assert_eq!(emphasised, [true, false, false, false, false, false, false]);

        // The units follow the config, not the numbers.
        let imperial = Hud {
            units: Units::Imperial,
            ..hud()
        };
        let cells = imperial.big_cells();
        assert_eq!(cells[0].label, "mph");
        assert_eq!(cells[0].value, "13.3");
        assert_eq!(cells[5].label, "mi");
    }

    /// The heart rate is a big number now, in the cell beside the watts and the cadence — and the
    /// gradient is in **none** of them: the app's number is the grade it sent to the trainer, the
    /// surface's offset included, so on a flat gravel route it reads as a climb.
    #[test]
    fn the_heart_rate_is_a_big_number_and_the_gradient_is_in_no_cell() {
        let with_strap = Hud {
            heart_rate_bpm: Some(141),
            ..hud()
        };
        assert_eq!(with_strap.big_cells()[3].label, "bpm");
        assert_eq!(with_strap.big_cells()[3].value, "141");

        let labels: Vec<&str> = hud().big_cells().iter().map(|cell| cell.label).collect();
        assert!(
            !labels.iter().any(|label| label.contains('%')),
            "no gradient in the HUD at all: {labels:?}"
        );
    }

    /// The gear cell says what the gear is worth for a real bike, and drops that half when the
    /// config carries no wheel constant.
    #[test]
    fn the_gear_cell_keeps_the_metres_per_crank_turn() {
        let gear = &hud().big_cells()[6];
        assert_eq!(gear.label, "Gear", "the unit is not in the label");
        assert_eq!(gear.note.as_deref(), Some("6.0 m/turn"));

        let without_wheel = Hud {
            metres_per_turn: None,
            ..hud()
        };
        let gear = &without_wheel.big_cells()[6];
        assert_eq!(gear.label, "Gear");
        assert_eq!(gear.note, None);
    }

    /// How many cells a window width holds: it breaks the row rather than squeezing the numbers
    /// into each other, and never reports more than there are cells.
    ///
    /// The gaps are part of the count, so the width it promises a cell is the width the cell
    /// really keeps — the fit used to ignore [`CELL_GAP`] and hand out 8 px less than the floor it
    /// was asked to hold (harmless at six cells, an overlap at seven).
    #[test]
    fn the_row_holds_as_many_cells_as_the_width_allows() {
        assert_eq!(cells_per_row(690.0, MIN_CELL_W), 7, "all seven fit");
        assert_eq!(cells_per_row(620.0, MIN_CELL_W), 6, "and the seventh wraps");
        assert_eq!(cells_per_row(470.0, MIN_CELL_W), 4);
        assert_eq!(cells_per_row(300.0, MIN_CELL_W), 3);
        assert_eq!(cells_per_row(120.0, MIN_CELL_W), 1);
        assert_eq!(cells_per_row(0.0, MIN_CELL_W), 1, "never zero");
        assert_eq!(cells_per_row(f32::NAN, MIN_CELL_W), 1);
        assert_eq!(cells_per_row(620.0, 0.0), 1, "a zero cell is nonsense");

        // What it promises, it keeps: `n` cells at the floor leave the cell at least that wide.
        for available in [MIN_W, 520.0, 690.0, 876.0, 1400.0] {
            let per_row = cells_per_row(available, MIN_CELL_W);
            let cell_w = (available - CELL_GAP * (per_row as f32 - 1.0)) / per_row as f32;
            assert!(
                cell_w >= MIN_CELL_W,
                "{per_row} cells in {available} leave {cell_w:.1}, below the floor"
            );
        }
    }

    /// Resizing the HUD re-arranges the numbers instead of clipping them: the default window is
    /// wide enough for all seven, and a narrow one gives them a second row. [`MIN_W`] is the
    /// narrowest that still holds two rows.
    #[test]
    fn a_narrow_hud_breaks_the_row_instead_of_clipping_it() {
        let default = crate::config::Ui::default();
        let wide = draw(
            &hud(),
            egui::vec2(default.overlay_width, default.overlay_height),
        );
        let narrow = draw(&hud(), egui::vec2(MIN_W, MIN_H));
        assert_eq!(number_rows(&wide), 1, "the seven on one row");
        assert!(
            number_rows(&narrow) > number_rows(&wide),
            "a narrow HUD needs more than one row: {} vs {}",
            number_rows(&narrow),
            number_rows(&wide)
        );
    }

    /// At the default width the seven numbers do not touch each other: a HUD whose values overlap is
    /// a HUD nobody can read, and "as many as fit" is only right if they fit.
    #[test]
    fn the_big_numbers_do_not_overlap() {
        let ui = crate::config::Ui::default();
        let output = draw(&hud(), egui::vec2(ui.overlay_width, ui.overlay_height));
        let mut boxes: Vec<egui::Rect> = Vec::new();
        for clipped in &output.shapes {
            if let egui::Shape::Text(text) = &clipped.shape
                && is_number(text)
            {
                boxes.push(egui::Rect::from_min_size(text.pos, text.galley.size()));
            }
        }
        assert_eq!(boxes.len(), 7, "seven numbers, one box each: {boxes:?}");
        for (index, one) in boxes.iter().enumerate() {
            for other in &boxes[index + 1..] {
                assert_eq!(
                    one.intersect(*other).area(),
                    0.0,
                    "{one:?} and {other:?} overlap"
                );
            }
        }

        // And at the smallest window the rider can make: the floor is a floor in *both* rows, not
        // only where the window happens to be wide.
        let small = draw(&hud(), egui::vec2(MIN_W, MIN_H));
        let mut boxes: Vec<egui::Rect> = Vec::new();
        for clipped in &small.shapes {
            if let egui::Shape::Text(text) = &clipped.shape
                && is_number(text)
            {
                boxes.push(egui::Rect::from_min_size(text.pos, text.galley.size()));
            }
        }
        assert_eq!(boxes.len(), 7, "seven numbers at the minimum too");
        for (index, one) in boxes.iter().enumerate() {
            for other in &boxes[index + 1..] {
                assert_eq!(
                    one.intersect(*other).area(),
                    0.0,
                    "at {MIN_W}x{MIN_H}: {one:?} and {other:?} overlap"
                );
            }
        }
    }

    /// The handles cover the plate and leave exactly the way back alone: none of them overlaps it
    /// (its clicks stay its own) and together they add up to the plate minus the button.
    #[test]
    fn the_handles_cover_everything_but_the_way_back() {
        let area = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(660.0, 130.0));
        let button = Rect::from_min_max(egui::pos2(590.0, 10.0), egui::pos2(648.0, 25.0));
        let handles = handle_rects(area, button);

        // Touching edges are fine (the bands around the button share them); an overlap with area
        // would swallow its clicks.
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

    /// The progress strip goes **under the numbers** and takes the room the window has left: with it a HUD
    /// shows the ride's own profile and where the rider is on it, without it nothing about the HUD changes.
    #[test]
    fn the_progress_strip_sits_under_the_numbers() {
        let ctx = crate::ui::style::headless_context();
        let ui = crate::config::Ui::default();
        let screen = Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(ui.overlay_width, ui.overlay_height),
        );
        let profile = crate::route::profile::ElevationProfile::from_route(
            &crate::training::route(
                crate::profiles::shipped()
                    .iter()
                    .find(|profile| profile.name.starts_with("Climb"))
                    .expect("the climb is built in"),
            ),
            &crate::config::Profile::default(),
        );
        let strip = ProgressStrip::Route(ProfileStrip {
            profile: &profile,
            steep_max_pct: 8.0,
            marks: crate::ui::profile::Marks {
                playhead_m: Some(5_000.0),
                ghost_m: Some(4_000.0),
                route_color: Color32::from_rgb(230, 60, 60),
            },
            view: crate::ui::profile::View::Gradient,
        });
        let frame = |with_strip: bool| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ui| {
                    assert!(
                        !show(ui, &hud(), if with_strip { Some(&strip) } else { None }),
                        "the way back was not clicked"
                    );
                },
            );
            output.textures_delta.clear();
            output
        };
        let plates = |output: &egui::FullOutput| -> Vec<Rect> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(rect) if rect.fill == crate::ui::profile::PLATE => {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .collect()
        };

        assert!(
            plates(&frame(false)).is_empty(),
            "a HUD without a strip draws no strip"
        );
        let with = frame(true);
        let strip_rect = plates(&with).first().copied().expect("the strip is drawn");
        assert!(
            strip_rect.width() > 600.0 && strip_rect.height() >= STRIP_LEAST_H,
            "the strip spans the HUD and is worth looking at: {strip_rect:?}"
        );
        // Under the numbers: every word the HUD sets stands above the strip, and the marker is on it.
        for clipped in &with.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                assert!(
                    text.visual_bounding_rect().max.y <= strip_rect.min.y + 1.0,
                    "a line of the HUD is written over the strip: {:?} against {:?}",
                    text.visual_bounding_rect(),
                    strip_rect
                );
            }
        }
        assert!(
            with.shapes.iter().any(|clipped| matches!(&clipped.shape,
                egui::Shape::LineSegment { stroke, .. }
                    if stroke.color == crate::ui::profile::PLAYHEAD_COLOR)),
            "and the rider is marked on it"
        );
    }

    /// One hand-over is one `StartDrag`, not one per frame — and a press on a label drags too. Both
    /// were bugs: a repeated `StartDrag` re-grabs the pointer and the window cannot be put down
    /// again, and a handle registered *before* the content is not hit where the text is.
    ///
    /// And it has to happen in the frame the button goes **down**: an interactive move carries the serial
    /// of the input event that triggered it, and the compositor takes that event to be the press — so a
    /// request that waits until egui calls it a drag arrives with a *motion* serial and the move is
    /// dropped ("das HUD lässt sich jetzt aber nicht mehr via Maus verschieben").
    #[test]
    fn dragging_asks_the_compositor_once_per_press_and_from_anywhere_on_the_plate() {
        let ctx = crate::ui::style::headless_context();
        let hud = hud();
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(660.0, 130.0));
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
                assert!(!show(ui, &hud, None), "the way back was not clicked");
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

        // A first pass with no input: egui hit-tests against the previous frame's widgets, so the
        // press has to have something to land on.
        frame(vec![]);
        // Pressed on the state word — a label, and exactly where a handle registered before the
        // content would fail to be hit.
        frame(vec![
            egui::Event::PointerMoved(egui::pos2(18.0, 16.0)),
            button(true, egui::pos2(18.0, 16.0)),
        ]);
        assert_eq!(sent.get(), 1, "the drag starts and asks once");
        // The same drag, still held: the window must not be handed over again.
        frame(vec![egui::Event::PointerMoved(egui::pos2(200.0, 16.0))]);
        frame(vec![egui::Event::PointerMoved(egui::pos2(340.0, 20.0))]);
        assert_eq!(sent.get(), 1, "the same drag stays one command");

        // Released, then a new drag: the latch has to re-arm.
        frame(vec![button(false, egui::pos2(340.0, 20.0))]);
        frame(vec![
            egui::Event::PointerMoved(egui::pos2(300.0, 110.0)),
            button(true, egui::pos2(300.0, 110.0)),
        ]);
        frame(vec![egui::Event::PointerMoved(egui::pos2(400.0, 118.0))]);
        assert_eq!(sent.get(), 2, "a second drag is a second move");

        // And a press with **no** movement at all hands the window over in the same frame: that is the input
        // event the move request has to carry, and waiting for a drag means the pointer has already moved.
        frame(vec![button(false, egui::pos2(400.0, 118.0))]);
        frame(vec![button(true, egui::pos2(120.0, 90.0))]);
        assert_eq!(
            sent.get(),
            3,
            "the press itself opens the move, without a motion to hang it on"
        );
    }

    /// A HUD the rider resized is recognised, our own size is not, and a size still moving is not
    /// believed yet.
    #[test]
    fn only_a_settled_size_that_is_not_ours_counts_as_the_rider_s() {
        let asked = egui::vec2(660.0, 130.0);
        let wider = egui::vec2(700.0, 130.0);
        assert!(
            !rider_resized(asked, asked, Some(asked)),
            "our own size is not the rider's"
        );
        assert!(
            !rider_resized(wider, asked, None),
            "the first frame of anything is not believed"
        );
        // The rider drags the window wider: the frame the new size appears is still a drag, the
        // one after it holds still - and that is the one that counts.
        assert!(
            !rider_resized(wider, asked, Some(asked)),
            "a size that has only just appeared is not a decision yet"
        );
        assert!(
            !rider_resized(wider, asked, Some(egui::vec2(690.0, 130.0))),
            "still moving"
        );
        assert!(
            rider_resized(wider, asked, Some(wider)),
            "not ours, and holding still"
        );
    }

    /// The default window is sized for what the HUD draws: with a chest strap, so the longest version,
    /// every line ends inside the plate. The height is a constant in the config and the lines are laid
    /// out here, so two points more of label is enough to push the last line out — and that is the kind
    /// of drift nobody notices until the heart rate is cut in half at the bottom edge.
    #[test]
    fn the_default_window_holds_every_line_of_the_hud() {
        let ui = crate::config::Ui::default();
        let screen = egui::vec2(ui.overlay_width, ui.overlay_height);
        let full = Hud {
            heart_rate_bpm: Some(141),
            ..hud()
        };
        let output = draw(&full, screen);
        let bottom = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.pos.y + text.galley.size().y),
                _ => None,
            })
            .fold(0.0f32, f32::max);
        assert!(
            bottom <= screen.y,
            "the HUD's lines end at {bottom:.1}, the window is {:.0} tall",
            screen.y
        );
    }

    /// The promise of [`MIN_W`] and [`MIN_H`]: at the smallest window the rider can drag the HUD
    /// to, all seven numbers are there, laid out in two rows, **and** the progress strip is drawn.
    /// The two constants are a pair — a narrower window would need a third row, a shorter one would
    /// drop the strip — so this is what keeps them honest against the layout.
    #[test]
    fn the_smallest_hud_holds_every_number_and_the_strip() {
        let ctx = crate::ui::style::headless_context();
        let screen = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(MIN_W, MIN_H));
        let profile = crate::route::profile::ElevationProfile::from_route(
            &crate::training::route(&crate::profiles::shipped()[0]),
            &crate::config::Profile::default(),
        );
        let strip = ProgressStrip::Route(ProfileStrip {
            profile: &profile,
            steep_max_pct: 8.0,
            marks: crate::ui::profile::Marks {
                playhead_m: Some(1_000.0),
                ..Default::default()
            },
            view: crate::ui::profile::View::Gradient,
        });
        let full = Hud {
            heart_rate_bpm: Some(141),
            ..hud()
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                assert!(
                    !show(ui, &full, Some(&strip)),
                    "the way back was not clicked"
                );
            },
        );
        output.textures_delta.clear();

        assert_eq!(
            number_rows(&output),
            2,
            "the seven take two rows at the minimum"
        );
        let values = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if is_number(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<String>>();
        assert_eq!(
            values,
            ["21.4", "154", "72", "141", "12:34", "4.12", "11/24"],
            "every number is drawn at the smallest window"
        );
        assert!(
            output.shapes.iter().any(|clipped| matches!(&clipped.shape,
                egui::Shape::Rect(rect) if rect.fill == crate::ui::profile::PLATE)),
            "and the strip is still a strip: {MIN_W}x{MIN_H}"
        );
    }

    /// A cell's label is struck **twice** and sits centred over its number — and neither of the two
    /// is something `ui.label` does. egui has no font weight, so the second strike *is* the weight;
    /// and in a centred layout `Label` puts the galley at `rect.center_top()`
    /// (`egui-0.36.2/src/widgets/label.rs:250`), i.e. it starts the text at the middle of the cell
    /// instead of centring it there. That is why the label and the number used to begin at the same
    /// point, half a cell to the right, and why the gear ran 22 px past the plate's right edge.
    #[test]
    fn a_label_is_struck_twice_for_weight_and_stays_centred_over_its_number() {
        let screen = egui::vec2(660.0, 130.0);
        let output = draw(&hud(), screen);

        let text = |wanted: &str| -> Vec<&egui::epaint::TextShape> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(shape) if shape.galley.text() == wanted => Some(shape),
                    _ => None,
                })
                .collect()
        };
        let middle = |shape: &egui::epaint::TextShape| shape.pos.x + shape.galley.size().x / 2.0;

        let strikes = text("km/h");
        assert_eq!(strikes.len(), 2, "one label, two strikes: {strikes:?}");
        assert!(
            (strikes[1].pos - strikes[0].pos - egui::vec2(BOLD_OFFSET, 0.0)).length() < 0.01,
            "the second strike is a fraction of a pixel to the right: {:?}",
            strikes.iter().map(|s| s.pos).collect::<Vec<_>>()
        );

        // Label and number share a middle — the number is not doubled, and it is not off to the side.
        let value = text("21.4");
        assert_eq!(value.len(), 1, "the number is not doubled");
        assert!(
            (middle(strikes[0]) - middle(value[0])).abs() < 1.0,
            "the label has to sit over its number: label {:.1}, number {:.1}",
            middle(strikes[0]),
            middle(value[0])
        );

        // And the widest of the seven stays on the plate: it used to be drawn past the window's edge.
        let gear = text("11/24");
        assert_eq!(gear.len(), 1);
        let right = gear[0].pos.x + gear[0].galley.size().x;
        assert!(
            right <= screen.x,
            "the gear has to stay inside the plate: it ends at {right:.1} of {:.0}",
            screen.x
        );
    }

    /// The plate **is** the window, edge to edge, and it carries no border and no corner radius.
    /// Both were wrong once: a `Frame` takes its size from its content, so the plate ended above the
    /// window's bottom edge (a band of nothing left under the white box) and leaned out over the
    /// right side — and the white rounded outline around the translucent plate is gone on request
    /// ("ohne den weissen Rand mit dem Radius").
    #[test]
    fn the_plate_fills_the_window_and_carries_no_border() {
        let screen = egui::vec2(660.0, 130.0);
        let output = draw(&hud(), screen);

        let plate = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == BACKDROP => Some(rect),
                _ => None,
            })
            .expect("the HUD paints its plate");
        assert!(
            (plate.rect.width() - screen.x).abs() < 1.0
                && (plate.rect.height() - screen.y).abs() < 1.0,
            "the plate has to be the window, edge to edge: {:?} in {screen:?}",
            plate.rect
        );
        assert_eq!(
            plate.corner_radius,
            egui::CornerRadius::ZERO,
            "no rounded corners: the plate is a plain rectangle"
        );
        assert!(
            !output.shapes.iter().any(|clipped| matches!(
                &clipped.shape,
                egui::Shape::Rect(rect) if rect.stroke.width > 0.0
            )),
            "no border: the white outline around the plate is gone"
        );
    }
}
