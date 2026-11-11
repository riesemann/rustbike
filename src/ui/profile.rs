//! The profile strip: the route over travelled distance, coloured by steepness, with a playhead for
//! the ride's position and a hover readout.
//!
//! Two views of the same data, because two kinds of ride are read differently:
//!
//! * **Elevation** ([`View::Elevation`]) for a route that came from a file: the question is "what is
//!   the shape of this place", so the strip scales to the route's own lowest and highest point.
//! * **Gradient** ([`View::Gradient`]) for a generated virtual route: a profile is *defined* as
//!   "this far at this gradient", so the question is "what is being asked of me", and the strip draws
//!   the gradient on a **fixed** axis. A constant 1 % then runs flat along its own line instead of
//!   filling the strip as if it were a mountain — an axis scaled to the route's own grades would turn
//!   0.98…1.02 % into a zigzag, which is exactly what a rider would read as climbing.
//!
//! Pure drawing — the numbers come from [`crate::route::profile`], which is
//! unit-tested on its own.

use egui::{Color32, FontId, Rect, Sense, Shape, Stroke, Ui, pos2, vec2};

use crate::route::profile::{ElevationProfile, ProfileReading, steepness};

/// The radius of the reference ride's ring **on this strip** — smaller than the map's, because the HUD's
/// strip can be fourteen pixels tall and a ring that filled it would be a blob rather than a mark. The
/// shape, the casing and the colour are the ones every view draws ([`crate::ui::ghost`]).
const GHOST_R: f32 = 5.0;

/// What the strip marks on the line: where the rider is, and where the ride being compared was.
///
/// One value rather than two arguments, because the two marks are read *against each other* — a playhead
/// without its ghost is a different picture, and a caller that forgot the colour would draw the ghost in
/// nothing at all. [`Default`] is "nothing marked", which is what a picture with no ride behind it wants.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Marks {
    /// The ride's own position, drawn as the white playhead.
    pub playhead_m: Option<f64>,
    /// The reference ride's position at this moment, drawn as the ring in the route's colour — `None`
    /// while there is no comparable earlier ride on this route (or the ride has not started).
    pub ghost_m: Option<f64>,
    /// The route's own colour (`[map] route_color`), so the ring is the same colour here as on the map
    /// and on the distance bar.
    pub route_color: Color32,
}

impl Default for Marks {
    fn default() -> Self {
        Self {
            playhead_m: None,
            ghost_m: None,
            route_color: Color32::WHITE,
        }
    }
}

/// Colour of the playhead — white, the one tone the strip's own green-to-red ramp
/// never produces.
///
/// It used to be the map arrow's blue, because it marks the same position. That
/// holds on the map, where the arrow sits on a map; on this strip the same blue
/// lands on a field of colour (the columns are the gradient) and disappeared in it
/// at a glance from the saddle. White also matches the line the shifting hint's
/// excerpt draws at the wheels, so "where I am" is one signal in both views.
pub const PLAYHEAD_COLOR: Color32 = Color32::WHITE;
/// What a profile is drawn on: the panel's strip and the compact HUD's strip alike, so the two read as the same
/// instrument.
pub const PLATE: Color32 = Color32::from_gray(28);

/// What `show` reports back: the widget response plus the reading under the
/// pointer, so the caller can drive a map marker from the same position.
pub struct ProfileResponse {
    pub response: egui::Response,
    pub hovered: Option<ProfileReading>,
}

/// Which of the strip's two pictures to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    /// Elevation over distance, scaled to the route's own range — for a route that is a place.
    Elevation,
    /// Gradient over distance on a fixed axis — for a route that is a set of stretches.
    Gradient,
}

/// The gradient view's axis, in percent: fixed, so the same gradient is the same height in every
/// session and two profiles can be compared by eye. −2 % gives a little room under the flat line.
pub const GRADIENT_AXIS_PCT: (f64, f64) = (-2.0, 10.0);

/// Where a gradient sits on the fixed axis, as a fraction of the plot's height from the bottom, 0..=1.
/// Anything outside the axis stays at its end rather than leaving the strip.
pub fn gradient_position(gradient_pct: f64) -> f32 {
    let (min_pct, max_pct) = GRADIENT_AXIS_PCT;
    if !gradient_pct.is_finite() {
        return 0.0;
    }
    ((gradient_pct - min_pct) / (max_pct - min_pct)).clamp(0.0, 1.0) as f32
}

/// The size of the small picture of a route that the two lists draw in front of a name, and how many
/// columns it has: one per pixel of its width, which is as fine as a picture can be. Both live here so
/// that the start screen's route rows and the history's rows are the same picture of the same thing.
pub const PREVIEW: egui::Vec2 = vec2(64.0, 20.0);
pub const PREVIEW_COLUMNS: usize = 64;

/// The plate a picture is drawn on: darker than the row it sits in, the way a text field is darker than
/// the page — a picture is a window into a route, not part of its name.
pub const PREVIEW_BG: Color32 = Color32::from_gray(24);

/// A route's gradients over its distance, one per column of [`PREVIEW_COLUMNS`]. The sampling and the
/// drawing have to agree about which point of the distance a column stands for, so they live together;
/// a column shows the point in its own middle.
pub fn preview_grades(total_m: f64, grade_at: impl Fn(f64) -> f64) -> Vec<f64> {
    grades_over(total_m, PREVIEW_COLUMNS, grade_at)
}

/// The same sampling for a picture of any width — the editor draws one across the page, so it asks for more
/// columns than a row's thumbnail. A column shows the point in its own middle, which is the rule the drawing
/// and the sampling share.
pub fn grades_over(total_m: f64, columns: usize, grade_at: impl Fn(f64) -> f64) -> Vec<f64> {
    (0..columns)
        .map(|column| {
            let frac = (column as f64 + 0.5) / columns.max(1) as f64;
            grade_at(frac * total_m)
        })
        .collect()
}

/// How many columns a picture that fills a page is drawn with — the editor's picture and the picker's strip
/// are the same picture of the same thing, so they are sampled the same way.
pub const WIDE_COLUMNS: usize = 240;

/// How tall a page-wide picture is, before the rider's scaling. One number for both pages that draw one, so
/// the editor's shape and the picker's shape are the same size on screen.
pub const STRIP_HEIGHT_PT: f32 = 110.0;

/// Every `columns`-th sample of a finer picture: a row's thumbnail out of the picture the strip draws, so a
/// route's shape is read once per file and shown at two sizes.
pub fn decimate(grades: &[f64], columns: usize) -> Vec<f64> {
    if grades.is_empty() || columns == 0 {
        return Vec::new();
    }
    (0..columns)
        .map(|column| grades[(column * grades.len() / columns).min(grades.len() - 1)])
        .collect()
}

/// Draw a picture of those gradients: one column per gradient, grown from the flat line, on the same
/// **fixed axis** and in the same colours as the strip — so a picture cannot promise something the ride
/// does not deliver. A level stretch is the flat line itself, which is what a rider has to be able to
/// tell apart from "no shape here at all".
pub fn preview(painter: &egui::Painter, rect: Rect, grades: &[f64], steep_max_pct: f64) {
    painter.rect_filled(rect, 2.0, PREVIEW_BG);
    if grades.is_empty() || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let base = rect.bottom() - gradient_position(0.0) * rect.height();
    let column = rect.width() / grades.len() as f32;
    for (index, grade) in grades.iter().enumerate() {
        let y = rect.bottom() - gradient_position(*grade) * rect.height();
        if (y - base).abs() < 0.5 {
            // Level: the flat line is the whole picture of it, and a zero-height rectangle is nothing
            // but shapes to sort through.
            continue;
        }
        let x = rect.left() + index as f32 * column;
        painter.rect_filled(
            Rect::from_min_max(pos2(x, y.min(base)), pos2(x + column.max(1.0), y.max(base))),
            0.0,
            gradient_color(steepness(*grade, steep_max_pct)),
        );
    }
    painter.line_segment(
        [pos2(rect.left(), base), pos2(rect.right(), base)],
        Stroke::new(1.0, Color32::from_gray(70)),
    );
}

/// One guide line's colour: a hairline of light over the plate, faint enough that the bars stay the picture and
/// strong enough to count kilometres by.
pub const KILOMETRE_LINE: Color32 = Color32::from_rgba_premultiplied(30, 30, 30, 70);

/// The fine guide lines of a picture: **one at every whole kilometre**, from edge to edge, drawn over the bars
/// because they are a scale and not a shape. No line at the very end — the plate's own edge is there.
///
/// A route shorter than a kilometre gets none: a single line a hair from the edge would read as a stretch
/// boundary in the editor, which is a different thing in a different colour.
pub fn kilometre_lines(painter: &egui::Painter, rect: Rect, total_m: f64) {
    if total_m.is_nan() || total_m <= 0.0 || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mut kilometre = 1.0_f64;
    while kilometre * 1000.0 < total_m {
        let x = rect.left() + (kilometre * 1000.0 / total_m) as f32 * rect.width();
        painter.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            egui::Stroke::new(1.0, KILOMETRE_LINE),
        );
        kilometre += 1.0;
    }
}

/// Green (flat) → yellow → red (steep) for a 0..1 steepness.
pub fn gradient_color(steepness: f32) -> Color32 {
    let t = steepness.clamp(0.0, 1.0);
    const FLAT: [f32; 3] = [70.0, 170.0, 80.0];
    const MEDIUM: [f32; 3] = [235.0, 205.0, 60.0];
    const STEEP: [f32; 3] = [215.0, 45.0, 35.0];
    let (from, to, f) = if t < 0.5 {
        (FLAT, MEDIUM, t / 0.5)
    } else {
        (MEDIUM, STEEP, (t - 0.5) / 0.5)
    };
    let lerp = |a: f32, b: f32| (a + f * (b - a)).round() as u8;
    Color32::from_rgb(
        lerp(from[0], to[0]),
        lerp(from[1], to[1]),
        lerp(from[2], to[2]),
    )
}

/// Draw the elevation strip into the available space.
///
/// `playhead_m` marks the position the ride currently shows, so the strip moves
/// with the bike instead of only reacting to the pointer.
/// Where a profile's picture is drawn, and how its two axes map into it.
///
/// One owner for the mappings every part of the picture shares — the columns, the outline, the playhead and the
/// hover readout — because the ride's panel and the compact HUD's strip draw the same picture into rectangles
/// of very different sizes, and a second copy of `distance → x` is how the two would come to disagree.
#[derive(Clone, Copy)]
struct Geometry {
    plot: Rect,
    total_m: f64,
    min_ele_m: f64,
    max_ele_m: f64,
    span_m: f64,
    /// The line that means "level" in the gradient view.
    flat_y: f32,
    view: View,
}

impl Geometry {
    fn of(plot: Rect, profile: &ElevationProfile, view: View) -> Self {
        let min_ele_m = profile.min_elevation_m.unwrap_or(0.0);
        let max_ele_m = profile.max_elevation_m.unwrap_or(0.0);
        Self {
            plot,
            // Never divide by zero on a perfectly flat track.
            total_m: profile.total_distance_m.max(1.0),
            min_ele_m,
            max_ele_m,
            span_m: (max_ele_m - min_ele_m).max(1.0),
            flat_y: plot.max.y - gradient_position(0.0) * plot.height(),
            view,
        }
    }

    fn x_of(&self, distance_m: f64) -> f32 {
        self.plot.min.x + (distance_m / self.total_m) as f32 * self.plot.width()
    }

    fn y_of(&self, elevation_m: f64) -> f32 {
        self.plot.max.y
            - ((elevation_m - self.min_ele_m) / self.span_m) as f32 * self.plot.height() * 0.9
    }

    /// The line a column grows from.
    fn base_y(&self) -> f32 {
        match self.view {
            View::Elevation => self.plot.max.y,
            View::Gradient => self.flat_y,
        }
    }

    /// The top of a reading's column. The elevation view grows each column from the bottom of the plot; the
    /// gradient view grows it up *and* down from the flat line, which is the one line on the picture that means
    /// "level" — so a downhill stretch is drawn downhill.
    fn top_of(&self, elevation_m: f64, gradient_pct: f64) -> f32 {
        match self.view {
            View::Elevation => self.y_of(elevation_m),
            View::Gradient => {
                self.plot.max.y - gradient_position(gradient_pct) * self.plot.height()
            }
        }
    }
}

/// The picture itself: the coloured columns, the outline of the track (per segment, never across a break) and
/// the playhead where the rider is.
///
/// The caller owns the rectangle and whatever it puts around it — axes, a legend, labels, or nothing at all.
fn picture(
    painter: &egui::Painter,
    geometry: &Geometry,
    profile: &ElevationProfile,
    steep_max_pct: f64,
    marks: Marks,
) {
    let plot = geometry.plot;
    // --- the coloured profile, one column per pixel -------------------------
    let columns = plot.width().max(1.0) as usize;
    for column in 0..columns {
        let frac = (column as f32 + 0.5) / columns as f32;
        let Some(reading) = profile.at_distance(frac as f64 * geometry.total_m) else {
            continue;
        };
        let x = plot.min.x + frac * plot.width();
        let y = geometry.top_of(reading.elevation_m, reading.gradient_pct);
        let base = geometry.base_y();
        let color = gradient_color(steepness(reading.gradient_pct, steep_max_pct));
        painter.rect_filled(
            Rect::from_min_max(pos2(x, y.min(base)), pos2(x + 1.0, y.max(base))),
            0.0,
            color,
        );
    }

    // --- outline, per segment (never across a break) ------------------------
    let mut current: Vec<egui::Pos2> = Vec::new();
    let mut current_segment = profile.samples[0].segment;
    for sample in &profile.samples {
        if sample.segment != current_segment {
            if current.len() >= 2 {
                painter.add(Shape::line(
                    current.clone(),
                    Stroke::new(1.0, Color32::from_gray(200)),
                ));
            }
            current.clear();
            current_segment = sample.segment;
        }
        current.push(pos2(
            geometry.x_of(sample.distance_m),
            geometry.top_of(sample.elevation_m, sample.gradient_pct),
        ));
    }
    if current.len() >= 2 {
        painter.add(Shape::line(
            current,
            Stroke::new(1.0, Color32::from_gray(200)),
        ));
    }

    // --- the reference ride, then the playhead ---------------------------------
    // The ghost first, so a rider who has caught the reference is never hidden by it — the same order
    // the map and the distance bar draw them in.
    if let Some(distance) = marks
        .ghost_m
        .filter(|d| (0.0..=geometry.total_m).contains(d))
        && let Some(reading) = profile.at_distance(distance)
    {
        crate::ui::ghost::ring(
            painter,
            pos2(
                geometry.x_of(distance),
                geometry.top_of(reading.elevation_m, reading.gradient_pct),
            ),
            GHOST_R,
            marks.route_color,
        );
    }

    // --- playhead (where the ride is) --------------------------------------
    if let Some(distance) = marks
        .playhead_m
        .filter(|d| (0.0..=geometry.total_m).contains(d))
    {
        let x = geometry.x_of(distance);
        painter.add(Shape::line_segment(
            [pos2(x, plot.min.y), pos2(x, plot.max.y)],
            Stroke::new(2.0, PLAYHEAD_COLOR),
        ));
        if let Some(reading) = profile.at_distance(distance) {
            painter.circle_filled(
                pos2(
                    x,
                    geometry.top_of(reading.elevation_m, reading.gradient_pct),
                ),
                4.0,
                PLAYHEAD_COLOR,
            );
        }
    }
}

/// The same picture in a strip, for the compact HUD: no axes, no legend, no labels, and the profile fills the
/// strip from edge to edge.
///
/// At a few dozen pixels tall the labels would be the only thing left of the profile — and what the rider reads
/// from a HUD is two things: the shape of what is coming, and where they are on it.
pub fn strip(
    ui: &mut Ui,
    profile: &ElevationProfile,
    steep_max_pct: f64,
    marks: Marks,
    view: View,
    height: f32,
) {
    // Nothing to draw is nothing at all: an empty plate on the HUD would be an instrument that says nothing.
    if profile.is_empty() {
        return;
    }
    let (rect, _response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return;
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, PLATE);
    let geometry = Geometry::of(rect, profile, view);
    picture(&painter, &geometry, profile, steep_max_pct, marks);
}

pub fn show(
    ui: &mut Ui,
    profile: &ElevationProfile,
    steep_max_pct: f64,
    marks: Marks,
    view: View,
) -> ProfileResponse {
    // Hoverable as well as clickable: the pointer drives the readout below, and the
    // response goes back to the caller — the ride view reads its hover and nothing
    // else, so no click seeks the ride today.
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 0.0, PLATE);

    if profile.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No elevation data for this route",
            FontId::proportional(13.0),
            Color32::from_gray(150),
        );
        return ProfileResponse {
            response,
            hovered: None,
        };
    }

    // Plot area with a little padding for the axis labels.
    let plot = Rect::from_min_max(
        pos2(rect.min.x + 8.0, rect.min.y + 14.0),
        pos2(rect.max.x - 8.0, rect.max.y - 18.0),
    );
    if plot.width() < 4.0 || plot.height() < 4.0 {
        return ProfileResponse {
            response,
            hovered: None,
        };
    }

    // The picture itself is drawn from one place (`picture`), which the compact HUD's strip uses too.
    let geometry = Geometry::of(plot, profile, view);
    picture(&painter, &geometry, profile, steep_max_pct, marks);

    // --- labels -------------------------------------------------------------
    match view {
        View::Elevation => {
            painter.text(
                pos2(rect.min.x + 8.0, plot.min.y - 2.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{:.0} m", geometry.max_ele_m),
                FontId::proportional(10.0),
                Color32::from_gray(170),
            );
            painter.text(
                pos2(rect.min.x + 8.0, plot.max.y + 2.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0} m", geometry.min_ele_m),
                FontId::proportional(10.0),
                Color32::from_gray(170),
            );
        }
        View::Gradient => {
            // The ends of the fixed axis, and the flat line itself: with a constant gradient the flat
            // line is the only thing in the picture that needs pointing at.
            painter.text(
                pos2(rect.min.x + 8.0, plot.min.y - 2.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{:.0} %", GRADIENT_AXIS_PCT.1),
                FontId::proportional(10.0),
                Color32::from_gray(170),
            );
            painter.text(
                pos2(rect.min.x + 8.0, plot.max.y + 2.0),
                egui::Align2::LEFT_TOP,
                format!("{:.0} %", GRADIENT_AXIS_PCT.0),
                FontId::proportional(10.0),
                Color32::from_gray(170),
            );
            painter.line_segment(
                [
                    pos2(plot.min.x, geometry.flat_y),
                    pos2(plot.max.x, geometry.flat_y),
                ],
                Stroke::new(1.0, Color32::from_gray(70)),
            );
            painter.text(
                pos2(plot.min.x + 4.0, geometry.flat_y - 2.0),
                egui::Align2::LEFT_BOTTOM,
                "flat",
                FontId::proportional(10.0),
                Color32::from_gray(140),
            );
        }
    }
    painter.text(
        pos2(plot.max.x, plot.max.y + 2.0),
        egui::Align2::RIGHT_TOP,
        format!("{:.1} km", geometry.total_m / 1000.0),
        FontId::proportional(10.0),
        Color32::from_gray(170),
    );
    // Centred under the profile: it is a caption for the whole strip, and the two
    // axis labels it would otherwise sit next to (the minimum elevation above it, the
    // end distance at the right) belong to the axes, not to it.
    painter.text(
        pos2(rect.center().x, rect.max.y - 2.0),
        egui::Align2::CENTER_BOTTOM,
        format!(
            "climbed {:.0} m · descended {:.0} m · steepest {:.1} %",
            profile.ascent_m, profile.descent_m, profile.max_gradient_pct
        ),
        FontId::proportional(11.0),
        Color32::from_gray(200),
    );

    // --- legend (green = flat, red = steep) --------------------------------
    let legend_w = 90.0f32;
    let legend = Rect::from_min_size(
        pos2(plot.max.x - legend_w, rect.min.y + 2.0),
        vec2(legend_w, 7.0),
    );
    let legend_columns = legend.width().max(1.0) as usize;
    for column in 0..legend_columns {
        let t = (column as f32 + 0.5) / legend_columns as f32;
        let x = legend.min.x + t * legend.width();
        painter.rect_filled(
            Rect::from_min_max(pos2(x, legend.min.y), pos2(x + 1.0, legend.max.y)),
            0.0,
            gradient_color(t),
        );
    }
    painter.text(
        pos2(legend.min.x, legend.max.y + 1.0),
        egui::Align2::LEFT_TOP,
        "0 %",
        FontId::proportional(9.0),
        Color32::from_gray(150),
    );
    painter.text(
        pos2(legend.max.x, legend.max.y + 1.0),
        egui::Align2::RIGHT_TOP,
        format!("{steep_max_pct:.0} %+"),
        FontId::proportional(9.0),
        Color32::from_gray(150),
    );

    // --- hover readout -----------------------------------------------------
    let mut hovered = None;
    if let Some(pointer) = response.hover_pos()
        && plot.contains(pointer)
    {
        let frac = ((pointer.x - plot.min.x) / plot.width()).clamp(0.0, 1.0);
        let distance = frac as f64 * geometry.total_m;
        if let Some(reading) = profile.at_distance(distance) {
            hovered = Some(reading);
            let x = geometry.x_of(distance);
            painter.add(Shape::line_segment(
                [pos2(x, plot.min.y), pos2(x, plot.max.y)],
                Stroke::new(1.0, Color32::from_white_alpha(120)),
            ));
            painter.circle_filled(
                pos2(
                    x,
                    geometry.top_of(reading.elevation_m, reading.gradient_pct),
                ),
                3.0,
                Color32::WHITE,
            );
            painter.text(
                pos2(x + 4.0, plot.min.y),
                egui::Align2::LEFT_TOP,
                format!(
                    "{:.2} km · {:.0} m · {:.1} %",
                    reading.distance_m / 1000.0,
                    reading.elevation_m,
                    reading.gradient_pct
                ),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
    }

    ProfileResponse { response, hovered }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile as ProfileConfig;

    /// The strip drawn through a bare `egui::Context` — no window, no GPU — plus the parts of it the
    /// tests argue about: the top edge of every coloured column, and the flat line.
    struct Drawn {
        columns: Vec<Rect>,
        flat_y: Option<f32>,
        plot: Rect,
        /// Every **stroked** circle, as `(centre, radius, colour)`: the reference ride's ring, which is
        /// drawn as two strokes. The rider's own marker is a *filled* circle and is not in here.
        rings: Vec<(egui::Pos2, f32, Color32)>,
        /// Where the white playhead's line ended up, and where it sits among the shapes — so a test can
        /// ask both "where is the rider" and "is the ghost drawn before him".
        playhead_x: Option<f32>,
        playhead_at: Option<usize>,
    }

    /// The colour a test paints the ring in — anything but the strip's own palette, so it cannot be
    /// confused with what the picture draws anyway.
    const ROUTE: Color32 = Color32::from_rgb(230, 60, 60);

    fn draw(profile: &ElevationProfile, view: View) -> Drawn {
        draw_marks(
            profile,
            view,
            Marks {
                playhead_m: Some(1_000.0),
                ..Default::default()
            },
        )
    }

    fn draw_marks(profile: &ElevationProfile, view: View, marks: Marks) -> Drawn {
        let ctx = crate::ui::style::headless_context();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 400.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| {
                let _ = show(ui, profile, 8.0, marks, view);
            },
        );
        output.textures_delta.clear();

        // The plot is the strip inset by the room its axis labels need — the same numbers `show` uses.
        let plot = Rect::from_min_max(
            egui::pos2(area.min.x + 8.0, area.min.y + 14.0),
            egui::pos2(area.max.x - 8.0, area.max.y - 18.0),
        );
        let mut columns = Vec::new();
        let mut flat_y = None;
        let mut rings = Vec::new();
        let mut playhead_x = None;
        let mut playhead_at = None;
        for (index, clipped) in output.shapes.iter().enumerate() {
            match &clipped.shape {
                egui::Shape::Circle(circle) if circle.stroke.width > 0.0 => {
                    rings.push((circle.center, circle.radius, circle.stroke.color));
                }
                egui::Shape::LineSegment { points, stroke } if stroke.color == PLAYHEAD_COLOR => {
                    playhead_x = Some(points[0].x);
                    playhead_at = Some(index);
                }
                // One pixel wide, not the background and tall enough not to be a legend swatch: a
                // column of the route. (The legend is drawn with the same primitive, one pixel per
                // step, seven pixels tall — which is exactly what a "the columns are level" test
                // would otherwise trip over six hundred pixels away.)
                egui::Shape::Rect(rect)
                    if (rect.rect.width() - 1.0).abs() < 0.01
                        && rect.fill != Color32::from_gray(28)
                        && rect.rect.height() > 8.0 =>
                {
                    columns.push(rect.rect);
                }
                egui::Shape::LineSegment { points, .. }
                    if (points[0].y - points[1].y).abs() < 0.01
                        && (points[0].x - plot.min.x).abs() < 0.01 =>
                {
                    flat_y = Some(points[0].y);
                }
                _ => {}
            }
        }
        Drawn {
            columns,
            flat_y,
            plot,
            rings,
            playhead_x,
            playhead_at,
        }
    }

    fn profile_of(training: &crate::training::TrainingProfile) -> ElevationProfile {
        ElevationProfile::from_route(&crate::training::route(training), &ProfileConfig::default())
    }

    /// The HUD's strip is the same picture as the panel's, in a strip and with nothing around it: the coloured
    /// columns and the playhead — and not one label, because at a strip's height a label would be the only
    /// thing left of the profile.
    #[test]
    fn the_strip_draws_the_picture_and_no_labels() {
        let profile = profile_of(
            crate::profiles::shipped()
                .iter()
                .find(|profile| profile.name.starts_with("Climb"))
                .expect("the climb is built in"),
        );
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(600.0, 46.0));
        let ctx = crate::ui::style::headless_context();
        let drawn = |profile: &ElevationProfile, playhead_m: f64| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(area),
                    ..Default::default()
                },
                |ui| {
                    strip(
                        ui,
                        profile,
                        8.0,
                        Marks {
                            playhead_m: Some(playhead_m),
                            ..Default::default()
                        },
                        View::Gradient,
                        area.height(),
                    );
                },
            );
            output.textures_delta.clear();
            output
        };

        // The plate is the strip's own rectangle, filled edge to edge, and nothing on it carries a word.
        let output = drawn(&profile, 5_000.0);
        let plate = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == PLATE => Some(rect.rect),
                _ => None,
            })
            .expect("the strip has a plate");
        assert_eq!(plate, area, "the strip fills the room it was given");
        assert!(
            !output
                .shapes
                .iter()
                .any(|clipped| matches!(clipped.shape, egui::Shape::Text(_))),
            "a strip this tall carries no labels"
        );
        let columns = output
            .shapes
            .iter()
            .filter(|clipped| {
                matches!(&clipped.shape, egui::Shape::Rect(rect)
                    if (rect.rect.width() - 1.0).abs() < 0.01 && rect.fill != PLATE)
            })
            .count();
        assert!(columns > 500, "the profile fills the strip: {columns}");
        let playhead = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::LineSegment { points, stroke } if stroke.color == PLAYHEAD_COLOR => {
                    Some(points[0].x)
                }
                _ => None,
            })
            .expect("the rider's marker");
        assert!(
            (playhead - area.center().x).abs() < 2.0,
            "halfway along a 10 km route is halfway across the strip: {playhead}"
        );

        // A ride with no elevation data draws nothing at all: a plate that says nothing is worse than none.
        let none = drawn(&ElevationProfile::default(), 0.0);
        assert!(
            none.shapes.is_empty(),
            "an empty profile is no strip: {:?}",
            none.shapes.len()
        );
    }

    #[test]
    fn the_colour_scale_runs_from_green_to_red() {
        let flat = gradient_color(0.0);
        let mid = gradient_color(0.5);
        let steep = gradient_color(1.0);
        assert!(flat.g() > flat.r(), "flat should be green: {flat:?}");
        assert!(steep.r() > steep.g(), "steep should be red: {steep:?}");
        assert!(
            mid.r() > 180 && mid.g() > 180,
            "middle should be yellow: {mid:?}"
        );
        let redness = |c: Color32| c.r() as i32 - c.g() as i32;
        assert!(redness(flat) < redness(mid) && redness(mid) < redness(steep));
    }

    /// A gradient sits where the fixed axis says, whatever the route it came from.
    #[test]
    fn a_gradient_sits_on_the_fixed_axis() {
        assert!(
            (gradient_position(0.0) - 2.0 / 12.0).abs() < 1e-6,
            "0 % is just above the floor"
        );
        assert_eq!(gradient_position(-2.0), 0.0);
        assert_eq!(gradient_position(10.0), 1.0);
        assert_eq!(gradient_position(99.0), 1.0, "past the top is the top");
        assert_eq!(gradient_position(-99.0), 0.0);
        assert_eq!(gradient_position(f64::NAN), 0.0);
    }

    /// The whole point of the gradient view: a **constant** gradient runs flat, and it sits on the
    /// axis at its real height instead of being stretched to fill the strip. On a 12 %-tall axis, 1 %
    /// is one twelfth of the plot above the flat line.
    #[test]
    fn a_constant_gradient_runs_flat_and_at_its_own_height() {
        let flat_profile = profile_of(&crate::profiles::shipped()[0]); // "Flat 20 km": 1 % throughout
        assert_eq!(crate::profiles::shipped()[0].name, "Flat 20 km");
        let drawn = draw(&flat_profile, View::Gradient);

        assert!(drawn.columns.len() > 100, "the columns are painted");
        let highest = drawn
            .columns
            .iter()
            .map(|rect| rect.min.y)
            .fold(f32::INFINITY, f32::min);
        let lowest = drawn
            .columns
            .iter()
            .map(|rect| rect.min.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            lowest - highest < 2.0,
            "a single 1 % stretch is a level line: the columns' tops span {:.1} px",
            lowest - highest
        );

        let flat_y = drawn.flat_y.expect("the flat line is drawn");
        let rise = flat_y - highest;
        let expected = 1.0 / 12.0 * drawn.plot.height();
        assert!(
            (rise - expected).abs() < 3.0,
            "1 % stands one twelfth of the plot above the flat line: {rise:.1} px vs {expected:.1} px"
        );
    }

    /// And two profiles are comparable: 5 % stands five times as far above the flat line as 1 % does,
    /// which is what an axis scaled to each route's own grades could never show.
    #[test]
    fn five_percent_stands_five_times_as_high_as_one_percent() {
        let one = draw(&profile_of(&crate::profiles::shipped()[0]), View::Gradient);
        // "Climb 10 km" starts with 1 km at 1 %, then 8 km at 5 %.
        let sessions = crate::profiles::shipped();
        let climb_profile = sessions
            .iter()
            .find(|profile| profile.name == "Climb 10 km")
            .expect("the climb is built in");
        let climb = draw(&profile_of(climb_profile), View::Gradient);

        let one_rise = one.flat_y.unwrap() - one.columns[5].min.y;
        let steepest = climb
            .columns
            .iter()
            .map(|rect| climb.flat_y.unwrap() - rect.min.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            (steepest / one_rise - 5.0).abs() < 0.3,
            "5 % is five times the height of 1 %: {steepest:.1} px vs {one_rise:.1} px"
        );
    }

    /// The elevation view is untouched: it still scales to the route's own range, so a file's shape
    /// fills the strip. The same 1 %-everywhere profile that is level in the gradient view climbs the
    /// whole height of the plot here.
    #[test]
    fn the_elevation_view_still_scales_to_its_own_route() {
        let drawn = draw(&profile_of(&crate::profiles::shipped()[0]), View::Elevation);
        let highest = drawn
            .columns
            .iter()
            .map(|rect| rect.min.y)
            .fold(f32::INFINITY, f32::min);
        let lowest = drawn
            .columns
            .iter()
            .map(|rect| rect.min.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            lowest - highest > drawn.plot.height() * 0.8,
            "the elevation shape fills the strip: {:.1} px of {:.1}",
            lowest - highest,
            drawn.plot.height()
        );
        assert!(drawn.flat_y.is_none(), "and there is no flat line in it");
    }

    /// The strip marks the ride being compared as well: a **ring** in the route's own colour, standing
    /// on the line where the earlier ride was at this moment — the same mark the map and the distance bar
    /// draw, so "how far ahead am I" is one signal in three views.
    #[test]
    fn the_reference_ride_is_a_ring_on_the_line() {
        let profile = profile_of(
            crate::profiles::shipped()
                .iter()
                .find(|p| p.name == "Flat 20 km")
                .expect("the flat profile is built in"),
        );
        let drawn = draw_marks(
            &profile,
            View::Gradient,
            Marks {
                playhead_m: Some(10_000.0),
                ghost_m: Some(4_000.0),
                route_color: ROUTE,
            },
        );

        // Two strokes, one centre, one radius: a ring, not a filled dot.
        assert_eq!(drawn.rings.len(), 2, "{:?}", drawn.rings);
        let (centre, radius, _) = drawn.rings[0];
        assert_eq!(
            drawn.rings[0].1, drawn.rings[1].1,
            "both strokes on one radius"
        );
        assert_eq!(drawn.rings[0].0, drawn.rings[1].0, "and on one centre");
        assert_eq!(
            drawn.rings[1].2, ROUTE,
            "the route's colour is the stroke on top"
        );
        assert_eq!(drawn.rings[0].2, crate::ui::ghost::CASING, "cased");

        // It stands where 4 km of 20 km is — a fifth of the way along the plot, and left of the rider.
        let expected_x = drawn.plot.min.x + drawn.plot.width() * 0.2;
        assert!(
            (centre.x - expected_x).abs() < 2.0,
            "the ring is at 4 km of a 20 km profile: {:.1} px vs {expected_x:.1} px",
            centre.x
        );
        let playhead_x = drawn.playhead_x.expect("the rider's marker");
        assert!(
            centre.x < playhead_x,
            "the ghost behind the rider is drawn to his left"
        );
        assert!(
            drawn.playhead_at.unwrap_or(0) > 0,
            "and the rider's marker is there to be drawn over it"
        );

        // On the line: the ring's centre is the profile's own height at that distance.
        let geometry = Geometry::of(drawn.plot, &profile, View::Gradient);
        let reading = profile.at_distance(4_000.0).expect("a reading at 4 km");
        let line_y = geometry.top_of(reading.elevation_m, reading.gradient_pct);
        assert!(
            (centre.y - line_y).abs() < 1.0,
            "the ring stands on the line: {:.1} px vs the line's {line_y:.1} px",
            centre.y
        );
        assert!(radius > 0.0);
    }

    /// A ride with no reference: no ring at all. That is the state most rides are in, so the strip has to
    /// be exactly the picture it was before the ghost existed.
    #[test]
    fn no_reference_ride_is_no_ring() {
        let profile = profile_of(&crate::profiles::shipped()[0]);
        for ghost_m in [None, Some(-5.0), Some(25_000.0)] {
            let drawn = draw_marks(
                &profile,
                View::Gradient,
                Marks {
                    playhead_m: Some(10_000.0),
                    ghost_m,
                    route_color: ROUTE,
                },
            );
            assert!(
                drawn.rings.is_empty(),
                "no ring for {ghost_m:?} on a 20 km profile: {:?}",
                drawn.rings
            );
        }
    }

    /// The ring answers the question it is there for: **which side of the reference ride the rider is
    /// on**. Ahead of it the ring is behind the playhead, behind it the ring is ahead — the same picture
    /// the distance bar draws on a line.
    #[test]
    fn the_ring_says_which_side_of_the_reference_ride_the_rider_is_on() {
        let profile = profile_of(&crate::profiles::shipped()[0]);
        let at = |ghost_m: f64| {
            draw_marks(
                &profile,
                View::Gradient,
                Marks {
                    playhead_m: Some(10_000.0),
                    ghost_m: Some(ghost_m),
                    route_color: ROUTE,
                },
            )
        };
        let playhead = at(0.0).playhead_x.expect("the rider's marker");
        assert!(
            at(4_000.0).rings[0].0.x < playhead,
            "a reference 6 km back sits behind the rider"
        );
        assert!(
            at(15_000.0).rings[0].0.x > playhead,
            "and one 5 km up the road sits in front of him"
        );
    }

    /// The playhead has to be findable at a glance on a strip whose every column is
    /// already a colour, so it must not be a colour the ramp itself produces.
    #[test]
    fn the_playhead_is_a_tone_the_gradient_ramp_never_makes() {
        assert_eq!(PLAYHEAD_COLOR, Color32::WHITE);
        for step in 0..=100 {
            let ramp = gradient_color(step as f32 / 100.0);
            assert_ne!(
                ramp, PLAYHEAD_COLOR,
                "the ramp reaches the playhead colour at {step} %"
            );
        }
    }
}
