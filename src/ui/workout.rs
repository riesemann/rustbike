//! The workout strip: what a session **prescribes**, and what was actually ridden over it.
//!
//! Where the elevation strip answers "how steep is it coming", this one answers the question an `.erg`
//! workout asks: "what am I supposed to hold, how long is it still, and did I hold it". One picture, in the
//! same place the route's profile stands, and in the same tones — the plate, the playhead and the amber are
//! the app's own ([`crate::ui::profile::PLATE`], [`crate::ui::profile::PLAYHEAD_COLOR`],
//! [`crate::ui::style::AMBER`]), so a rider who switches between a route and a workout does not switch
//! instruments.
//!
//! Three things are drawn, and their order is their meaning:
//!
//! * the **prescription**, as a filled shape (amber, washed) whose top edge is the load the workout asks
//!   for — flat while a block holds, sloping where the file ramps, stepping where it steps. It is drawn
//!   straight from [`ErgWorkout::segments`] and **not** smoothed: a prescription is exact, and a rounded
//!   corner would draw a ramp nobody prescribed;
//! * what was **ridden**, as one thin pale line over it, smoothed the way the graph view smooths its own
//!   ([`crate::ui::graph::smooth`]) — one look for every line of data in the app;
//! * the **playhead**, the same white line the profile strip draws, walking the picture as the ride runs.

use egui::{Align2, Color32, FontId, Rect, Shape, Stroke};

use crate::erg::ErgWorkout;
use crate::ride::Sample;
use crate::units::Units;

/// The prescription's own line: the app's amber, because that is what this app paints "what is being asked of
/// you" in — the gradient strip's hills, the graph's dashed target, the telemetry's Target cell.
pub(crate) const LOAD: Color32 = crate::ui::style::AMBER;
/// The wash under that line: the ground the ridden line is read against, and **blue**.
///
/// It used to be the amber itself, washed dark, and that was the thing wrong with this picture: what was
/// actually ridden is one **white** line over it, and a washed amber is bright enough that the white line sank
/// into its own ground exactly where the session was hardest. Blue is far from the white in every way that
/// matters, and the **edge** keeps the amber — the meaning of the amber is the prescription, and that belongs
/// on the line, not on the area behind it. A tone of its own rather than [`crate::ui::style::BLUE`]: that navy
/// means "this is the one" (the map's marker, the marker in front of the picked route), and a ground is not a
/// mark.
const LOAD_FILL_COLOR: Color32 = Color32::from_rgb(45, 105, 170);
/// How much of that blue the filled shape keeps: enough to read as the session's own ground, dark enough that
/// the white line over it stays the brightest thing on the plate.
const LOAD_FILL: f32 = 0.55;

/// The wash as it is actually painted — the blue above, dimmed. The card fills its own columns with it
/// (it paints into a pixel buffer, not through egui), so the thumbnail, the strip and the picture cannot
/// come out three different colours.
pub(crate) fn wash() -> Color32 {
    LOAD_FILL_COLOR.gamma_multiply(LOAD_FILL)
}
/// The edge along the top of the prescription — the line that is the target itself.
const LOAD_EDGE: f32 = 2.0;
/// The same edge in a **thumbnail**: thinner, because a row's picture is a few dozen pixels tall and a 2 px
/// line over it would be a slab rather than the shape of the load.
const THUMB_EDGE: f32 = 1.2;
/// What was ridden: pale, and thinner than the prescription's edge, so it reads as *the rider's own line*
/// drawn over the session rather than as a second prescription.
const RIDDEN: Color32 = Color32::from_gray(232);
const RIDDEN_WIDTH: f32 = 1.6;

/// The strip's own numbers: the axis captions under the plot, and the room they take.
const AXIS_H: f32 = 18.0;
const AXIS_PT: f32 = 13.0;
const PAD: f32 = 6.0;

/// What the strip draws: the workout, how far the ride is, and what it has actually pushed so far.
///
/// Borrowed throughout — the workout belongs to the engine ([`crate::ride::Drive::Erg`]) and the samples to
/// the recorder, so the strip is a window onto them and not a third copy of the ride.
#[derive(Debug, Clone, Copy)]
pub struct Strip<'a> {
    pub workout: &'a ErgWorkout,
    /// How far into the ride the playhead stands, in **moving** seconds — the same clock the workout is
    /// read against.
    pub elapsed_s: f64,
    /// The ride's own samples, as the recorder wrote them. The strip pulls the power out of them itself, so
    /// a caller has one thing to hand over and not a series it has to remember to keep in step.
    pub samples: &'a [Sample],
}

/// The power the ride actually pushed, `(moving seconds, watts)`, one entry per sample that carried one — a
/// ride without a power meter simply has none, and the strip then draws the prescription alone.
fn ridden(samples: &[Sample]) -> Vec<(f64, f64)> {
    samples
        .iter()
        .filter_map(|sample| {
            sample
                .power_w
                .map(|watts| (sample.elapsed_s, f64::from(watts)))
        })
        .collect()
}

/// The strip in the ride view's bottom panel: as tall as the panel gives it, with its time axis under it.
pub fn show(ui: &mut egui::Ui, strip: &Strip) {
    if strip.workout.duration_s() <= 0.0 {
        return;
    }
    let (rect, _response) = ui.allocate_exact_size(ui.available_size(), egui::Sense::hover());
    if rect.width() < 40.0 || rect.height() < 20.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, crate::ui::profile::PLATE);
    let plot = Rect::from_min_max(
        egui::pos2(rect.min.x + PAD, rect.min.y + PAD),
        egui::pos2(rect.max.x - PAD, rect.max.y - AXIS_H),
    );
    if plot.height() < 8.0 {
        return;
    }
    paint(&painter, plot, strip, &ridden(strip.samples));
    draw_axis(&painter, plot, strip);
}

/// The same picture in the compact HUD: no axis and no captions, filling the strip from edge to edge — at a
/// few dozen pixels tall a caption would be the only thing left of the workout.
pub fn small(ui: &mut egui::Ui, strip: &Strip, height: f32) {
    if strip.workout.duration_s() <= 0.0 {
        return;
    }
    let (rect, _response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height),
        egui::Sense::hover(),
    );
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, crate::ui::profile::PLATE);
    paint(&painter, rect, strip, &ridden(strip.samples));
}

/// The load a picture is scaled to: the highest thing anyone asked for or rode, with a little air over it so
/// a peak is not a line against the top edge.
///
/// Taken from the two numbers rather than from a [`Strip`], because the **thumbnail** of a workout is scaled
/// by the same rule and has no ride behind it yet ([`thumb`]): one rule, one place.
fn ceiling_w(asked_w: f64, ridden_w: f64) -> f64 {
    let top = asked_w.max(ridden_w).max(50.0);
    (top * 1.12).ceil()
}

/// Where a time stands across the plot, and where a load stands up it. Both clamp: nothing is drawn outside
/// the box the panel gave.
fn x_of(at_s: f64, duration_s: f64, plot: Rect) -> f32 {
    let fraction = if duration_s > 0.0 {
        (at_s / duration_s).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    plot.min.x + plot.width() * fraction
}

fn y_of(watts: f64, ceiling_w: f64, plot: Rect) -> f32 {
    let fraction = if ceiling_w > 0.0 {
        (watts / ceiling_w).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    plot.max.y - plot.height() * fraction
}

/// The prescription, the ridden line and the playhead, in that order — so the session is the ground the
/// rider's own line is read against, and the playhead stays visible on all of it.
fn paint(painter: &egui::Painter, plot: Rect, strip: &Strip, ridden: &[(f64, f64)]) {
    let duration = strip.workout.duration_s();
    let ceiling = ceiling_w(strip.workout.peak_w(), ridden_top(ridden));

    // The prescription: the polyline through the marks, filled down to the floor. Built from the segments
    // (a step is an instant and has none) so the shape is the file's own arithmetic and not a re-invention
    // of it.
    let mut top: Vec<egui::Pos2> = Vec::new();
    for segment in strip.workout.segments() {
        if top.is_empty() {
            top.push(egui::pos2(
                x_of(segment.start_s, duration, plot),
                y_of(segment.from_w, ceiling, plot),
            ));
        }
        top.push(egui::pos2(
            x_of(segment.end_s, duration, plot),
            y_of(segment.to_w, ceiling, plot),
        ));
    }
    if top.len() >= 2 {
        let floor: Vec<egui::Pos2> = top
            .iter()
            .map(|point| egui::pos2(point.x, plot.max.y))
            .collect();
        painter.add(Shape::mesh(crate::ui::graph::band_mesh(
            &top,
            &floor,
            wash(),
        )));
        painter.add(Shape::line(top, Stroke::new(LOAD_EDGE, LOAD)));
    }

    // What was ridden, over it: one thin line, smoothed like every other line of data in the app.
    if ridden.len() >= 2 {
        let points: Vec<egui::Pos2> = ridden
            .iter()
            .map(|(at_s, watts)| {
                egui::pos2(x_of(*at_s, duration, plot), y_of(*watts, ceiling, plot))
            })
            .collect();
        painter.add(Shape::line(
            crate::ui::graph::smooth(&points),
            Stroke::new(RIDDEN_WIDTH, RIDDEN),
        ));
    }

    // Where the ride is: the same white playhead the profile strip draws.
    let x = x_of(strip.elapsed_s, duration, plot);
    painter.line_segment(
        [egui::pos2(x, plot.min.y), egui::pos2(x, plot.max.y)],
        Stroke::new(2.0, crate::ui::profile::PLAYHEAD_COLOR),
    );
}

/// The highest load the picture has to hold: what was asked for, and what was actually pushed.
fn ridden_top(ridden: &[(f64, f64)]) -> f64 {
    ridden.iter().map(|(_, watts)| *watts).fold(0.0, f64::max)
}

/// A workout's **thumbnail**: the prescription alone, filled and edged exactly as the strip draws it, on the
/// workout's own scale.
///
/// The same drawing as the ride view's strip without the ridden line and the playhead — nothing has been
/// ridden yet, and that is the whole difference. One shape for the row, the picture above the foot and the
/// ride itself, so a workout cannot look like two different workouts on two screens: the rule the route's
/// pictures already follow ([`crate::ui::profile::preview`] draws theirs).
pub fn thumb(painter: &egui::Painter, rect: Rect, workout: &ErgWorkout) {
    painter.rect_filled(rect, 2.0, crate::ui::profile::PREVIEW_BG);
    let top = outline(workout, rect);
    if top.len() >= 2 {
        let floor: Vec<egui::Pos2> = top
            .iter()
            .map(|point| egui::pos2(point.x, rect.max.y))
            .collect();
        painter.add(Shape::mesh(crate::ui::graph::band_mesh(
            &top,
            &floor,
            wash(),
        )));
        painter.add(Shape::line(top, Stroke::new(THUMB_EDGE, LOAD)));
    }
}

/// The prescription's **top edge** as a polyline inside `rect` — the shape the thumbnail and the strip
/// draw, and this one owner is why neither of them can come out a different shape.
///
/// The **card** draws the same picture into a pixel buffer rather than through egui, so it asks for the
/// outline and fills its own columns down from it; a second copy of [`x_of`]/[`y_of`] there would be a
/// second answer to "where does this load stand", which is exactly the kind of copy that drifts.
pub(crate) fn outline(workout: &ErgWorkout, rect: Rect) -> Vec<egui::Pos2> {
    let duration = workout.duration_s();
    if duration <= 0.0 || rect.width() <= 1.0 || rect.height() <= 1.0 {
        return Vec::new();
    }
    let ceiling = ceiling_w(workout.peak_w(), 0.0);
    let mut top: Vec<egui::Pos2> = Vec::new();
    for segment in workout.segments() {
        if top.is_empty() {
            top.push(egui::pos2(
                x_of(segment.start_s, duration, rect),
                y_of(segment.from_w, ceiling, rect),
            ));
        }
        top.push(egui::pos2(
            x_of(segment.end_s, duration, rect),
            y_of(segment.to_w, ceiling, rect),
        ));
    }
    top
}

/// The time axis under the plot: the round spans of the ride's own clock, the same walk the graph's axis
/// makes ([`crate::ui::graph::time_step`]), so a workout and a ride are read off one kind of ruler.
fn draw_axis(painter: &egui::Painter, plot: Rect, strip: &Strip) {
    let duration = strip.workout.duration_s();
    if duration <= 0.0 {
        return;
    }
    let dim = Color32::from_gray(150);
    let step = crate::ui::graph::time_step(duration);
    let mut at = 0.0;
    while at <= duration + 1e-6 {
        painter.text(
            egui::pos2(x_of(at, duration, plot), plot.max.y + 2.0),
            Align2::CENTER_TOP,
            Units::format_duration(at),
            FontId::proportional(AXIS_PT),
            dim,
        );
        at += step;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::style::headless_context;

    /// A workout the way a file writes one: load over time, in absolute watts.
    fn workout(file: &str) -> ErgWorkout {
        let text = format!(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n{file}[END COURSE DATA]\n"
        );
        crate::erg::parse(&text, None, None).expect("the test's own workout parses")
    }

    /// One sample a second at a steady power, the way the recorder writes them.
    fn steady(seconds: u32, watts: i16) -> Vec<Sample> {
        (0..=seconds)
            .map(|second| {
                let elapsed_s = f64::from(second);
                Sample {
                    wall_s: elapsed_s,
                    elapsed_s,
                    distance_m: 0.0,
                    lat: None,
                    lon: None,
                    elevation_m: None,
                    gradient_real_pct: 0.0,
                    gradient_ridden_pct: 0.0,
                    speed_kmh: 0.0,
                    trainer_speed_kmh: 0.0,
                    power_w: Some(watts),
                    cadence_rpm: None,
                    heart_rate_bpm: None,
                    paused: false,
                }
            })
            .collect()
    }

    /// A frame of the strip, drawn through a bare `egui::Context` — no window, no GPU.
    fn draw(strip: &Strip) -> egui::FullOutput {
        let ctx = headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(800.0, 160.0),
                )),
                ..Default::default()
            },
            |ui| show(ui, strip),
        );
        output.textures_delta.clear();
        output
    }

    /// The amber edges the strip painted, as their own points — the prescription's top edge is the line this
    /// strip exists for, so it is the thing the test argues about.
    fn prescription(output: &egui::FullOutput) -> Vec<Vec<egui::Pos2>> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path)
                    if matches!(path.stroke.color, egui::epaint::ColorMode::Solid(c) if c == LOAD) =>
                {
                    Some(path.points.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// The strip draws the session's own prescription — and it **steps** where the file steps, because that
    /// is what the trainer will do.
    #[test]
    fn the_strip_draws_the_prescription_with_the_files_own_steps() {
        let workout = workout("0.0 150\n2.0 150\n2.0 300\n4.0 300\n");
        let samples = steady(240, 200);
        let output = draw(&Strip {
            workout: &workout,
            elapsed_s: 120.0,
            samples: &samples,
        });

        let edges = prescription(&output)
            .pop()
            .expect("the prescription's edge");
        let levels: Vec<f32> = edges.iter().map(|point| point.y).collect();
        // The two loads, and the same load at both ends of its block: four corners, two heights.
        let top = levels.iter().copied().fold(f32::INFINITY, f32::min);
        let bottom = levels.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            bottom - top > 10.0,
            "150 W and 300 W are drawn as two heights: {levels:?}"
        );
        // The step is a vertical run at one x, which is what makes it a step and not a ramp.
        let at_step: Vec<&egui::Pos2> = edges
            .iter()
            .filter(|point| (point.y - bottom).abs() < 0.01)
            .collect();
        assert!(at_step.len() >= 2, "the lower level is drawn on both sides");
    }

    /// An empty workout draws nothing at all: a strip with no session in it must not paint a floor line at
    /// zero and look like a prescription to hold nothing.
    #[test]
    fn a_workout_with_no_length_draws_nothing() {
        // Both marks on the same minute: a length of zero, which is the file rule for "nothing to ride".
        let workout = workout("0.0 200\n0.0 200\n");
        assert_eq!(workout.duration_s(), 0.0);
        let samples = steady(60, 200);
        let output = draw(&Strip {
            workout: &workout,
            elapsed_s: 0.0,
            samples: &samples,
        });
        assert!(prescription(&output).is_empty(), "no length, no picture");
    }

    /// The wash under the prescription is **blue**, and the line along its top stays the amber that means "what
    /// is asked of you" everywhere else in the app. The white ridden line — the reason the wash is not amber —
    /// reads against a ground that is far from it.
    #[test]
    fn the_wash_is_blue_and_the_prescription_stays_amber() {
        let workout = workout("0.0 150\n2.0 150\n2.0 300\n4.0 300\n");
        let samples = steady(240, 200);
        let output = draw(&Strip {
            workout: &workout,
            elapsed_s: 120.0,
            samples: &samples,
        });

        let wash = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Mesh(mesh) => mesh.vertices.first().map(|vertex| vertex.color),
                _ => None,
            })
            .expect("the prescription is filled");
        assert_ne!(wash, LOAD, "the wash is not the amber the line is");
        assert!(wash.b() > wash.r(), "the wash is blue, not amber: {wash:?}");
        assert!(
            wash.b() > 80 && wash.r() < 80,
            "dark enough for a white line to read on it: {wash:?}"
        );
        // And the prescription's own edge still wears the amber.
        let edges = prescription(&output);
        assert_eq!(edges.len(), 1, "one edge, one line: {}", edges.len());
    }

    /// The scale has air over the peak — a prescription that touches the top edge reads as one that was cut
    /// off, and the ridden line is the one that has to stay inside the box.
    #[test]
    fn the_peak_keeps_its_head_room() {
        assert_eq!(
            ceiling_w(300.0, 0.0),
            337.0,
            "300 W plus 12 % of air, rounded up to a whole watt"
        );
        assert_eq!(
            ceiling_w(300.0, 380.0),
            426.0,
            "and what was ridden counts too: a ride above the prescription has to fit"
        );
        assert_eq!(
            ceiling_w(0.0, 0.0),
            57.0,
            "a floor of 50 W, with the same 12 % over it: nothing is scaled to zero"
        );
    }

    /// A workout's **thumbnail** is the prescription alone: filled, edged in the amber, and drawn on the same
    /// scale the strip uses — the row, the page above the foot and the ride itself are one picture.
    #[test]
    fn the_thumbnail_draws_the_prescription_and_nothing_else() {
        let steps = workout("0.0 150\n2.0 150\n2.0 300\n4.0 300\n");
        let ctx = headless_context();
        let rect = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(120.0, 40.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let painter = ui.painter_at(rect);
                thumb(&painter, rect, &steps);
            },
        );
        output.textures_delta.clear();

        assert!(
            output
                .shapes
                .iter()
                .any(|clipped| matches!(clipped.shape, egui::Shape::Mesh(_))),
            "the prescription is filled"
        );
        let edges = prescription(&output);
        assert_eq!(edges.len(), 1, "one edge, one line: {}", edges.len());
        // Two levels (a step) and head room over the peak, exactly as the strip draws it.
        let levels: Vec<f32> = edges[0].iter().map(|point| point.y).collect();
        let top = levels.iter().copied().fold(f32::INFINITY, f32::min);
        let bottom = levels.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(bottom - top > 4.0, "the step is a shape: {levels:?}");
        assert!(top > rect.top(), "the peak keeps its head room: {top}");
        // …and the floor of the plate is the scale's own zero: the 150 W level stands at 150 W of the 336 W
        // ceiling the picture is drawn on — the same rule the strip scales by, so the two cannot disagree.
        let expected = f64::from(rect.height()) * (150.0 / 336.0);
        assert!(
            (f64::from(rect.bottom() - bottom) - expected).abs() < 0.5,
            "the lower level stands where 150 W is on this scale: {bottom} against {expected:.1} above the \
             floor"
        );

        // A workout with no length draws nothing at all.
        let empty = workout("0.0 200\n0.0 200\n");
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(400.0, 200.0),
                )),
                ..Default::default()
            },
            |ui| {
                let painter = ui.painter_at(rect);
                thumb(&painter, rect, &empty);
            },
        );
        output.textures_delta.clear();
        assert!(
            prescription(&output).is_empty(),
            "no length, no picture to draw"
        );
    }
}
