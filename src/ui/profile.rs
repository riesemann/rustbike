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

/// Colour of the playhead — white, the one tone the strip's own green-to-red ramp
/// never produces.
///
/// It used to be the map arrow's blue, because it marks the same position. That
/// holds on the map, where the arrow sits on a map; on this strip the same blue
/// lands on a field of colour (the columns are the gradient) and disappeared in it
/// at a glance from the saddle. White also matches the line the shifting hint's
/// excerpt draws at the wheels, so "where I am" is one signal in both views.
pub const PLAYHEAD_COLOR: Color32 = Color32::WHITE;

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
    (0..PREVIEW_COLUMNS)
        .map(|column| {
            let frac = (column as f64 + 0.5) / PREVIEW_COLUMNS as f64;
            grade_at(frac * total_m)
        })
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
pub fn show(
    ui: &mut Ui,
    profile: &ElevationProfile,
    steep_max_pct: f64,
    playhead_m: Option<f64>,
    view: View,
) -> ProfileResponse {
    // Hoverable as well as clickable: the pointer drives the readout below, and the
    // response goes back to the caller — the ride view reads its hover and nothing
    // else, so no click seeks the ride today.
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, 0.0, Color32::from_gray(28));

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

    let min_ele = profile.min_elevation_m.unwrap_or(0.0);
    let max_ele = profile.max_elevation_m.unwrap_or(0.0);
    // Never divide by zero on a perfectly flat track.
    let span = (max_ele - min_ele).max(1.0);
    let total = profile.total_distance_m.max(1.0);

    let x_of = |d: f64| plot.min.x + (d / total) as f32 * plot.width();
    let y_of = |ele: f64| plot.max.y - ((ele - min_ele) / span) as f32 * plot.height() * 0.9;

    // Where a reading's edge is drawn, and from where. The elevation view grows each column from the
    // bottom of the plot, the gradient view grows it up *and* down from the flat line, which is the
    // one line on the picture that means "level" — so a downhill stretch is drawn downhill.
    let top_of = |elevation_m: f64, gradient_pct: f64| match view {
        View::Elevation => y_of(elevation_m),
        View::Gradient => plot.max.y - gradient_position(gradient_pct) * plot.height(),
    };
    let flat_y = plot.max.y - gradient_position(0.0) * plot.height();
    let base_y = match view {
        View::Elevation => plot.max.y,
        View::Gradient => flat_y,
    };

    // --- the coloured profile, one column per pixel -------------------------
    let columns = plot.width().max(1.0) as usize;
    for column in 0..columns {
        let frac = (column as f32 + 0.5) / columns as f32;
        let Some(reading) = profile.at_distance(frac as f64 * total) else {
            continue;
        };
        let x = plot.min.x + frac * plot.width();
        let y = top_of(reading.elevation_m, reading.gradient_pct);
        let color = gradient_color(steepness(reading.gradient_pct, steep_max_pct));
        painter.rect_filled(
            Rect::from_min_max(pos2(x, y.min(base_y)), pos2(x + 1.0, y.max(base_y))),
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
            x_of(sample.distance_m),
            top_of(sample.elevation_m, sample.gradient_pct),
        ));
    }
    if current.len() >= 2 {
        painter.add(Shape::line(
            current,
            Stroke::new(1.0, Color32::from_gray(200)),
        ));
    }

    // --- labels -------------------------------------------------------------
    match view {
        View::Elevation => {
            painter.text(
                pos2(rect.min.x + 8.0, plot.min.y - 2.0),
                egui::Align2::LEFT_BOTTOM,
                format!("{max_ele:.0} m"),
                FontId::proportional(10.0),
                Color32::from_gray(170),
            );
            painter.text(
                pos2(rect.min.x + 8.0, plot.max.y + 2.0),
                egui::Align2::LEFT_TOP,
                format!("{min_ele:.0} m"),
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
                [pos2(plot.min.x, flat_y), pos2(plot.max.x, flat_y)],
                Stroke::new(1.0, Color32::from_gray(70)),
            );
            painter.text(
                pos2(plot.min.x + 4.0, flat_y - 2.0),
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
        format!("{:.1} km", total / 1000.0),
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

    // --- playhead (where the ride is) --------------------------------------
    if let Some(distance) = playhead_m.filter(|d| (0.0..=total).contains(d)) {
        let x = x_of(distance);
        painter.add(Shape::line_segment(
            [pos2(x, plot.min.y), pos2(x, plot.max.y)],
            Stroke::new(2.0, PLAYHEAD_COLOR),
        ));
        if let Some(reading) = profile.at_distance(distance) {
            painter.circle_filled(
                pos2(x, top_of(reading.elevation_m, reading.gradient_pct)),
                4.0,
                PLAYHEAD_COLOR,
            );
        }
    }

    // --- hover readout -----------------------------------------------------
    let mut hovered = None;
    if let Some(pointer) = response.hover_pos()
        && plot.contains(pointer)
    {
        let frac = ((pointer.x - plot.min.x) / plot.width()).clamp(0.0, 1.0);
        let distance = frac as f64 * total;
        if let Some(reading) = profile.at_distance(distance) {
            hovered = Some(reading);
            let x = x_of(distance);
            painter.add(Shape::line_segment(
                [pos2(x, plot.min.y), pos2(x, plot.max.y)],
                Stroke::new(1.0, Color32::from_white_alpha(120)),
            ));
            painter.circle_filled(
                pos2(x, top_of(reading.elevation_m, reading.gradient_pct)),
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
    }

    fn draw(profile: &ElevationProfile, view: View) -> Drawn {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 400.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| {
                let _ = show(ui, profile, 8.0, Some(1_000.0), view);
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
        for clipped in &output.shapes {
            match &clipped.shape {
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
        }
    }

    fn profile_of(training: &crate::training::TrainingProfile) -> ElevationProfile {
        ElevationProfile::from_route(&crate::training::route(training), &ProfileConfig::default())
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
        let flat_profile = profile_of(&crate::training::PROFILES[0]); // "Flat 20 km": 1 % throughout
        assert_eq!(crate::training::PROFILES[0].name, "Flat 20 km");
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
        let one = draw(&profile_of(&crate::training::PROFILES[0]), View::Gradient);
        // "Climb 10 km" starts with 1 km at 1 %, then 8 km at 5 %.
        let climb = draw(&profile_of(&crate::training::PROFILES[2]), View::Gradient);
        assert_eq!(crate::training::PROFILES[2].name, "Climb 10 km");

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
        let drawn = draw(&profile_of(&crate::training::PROFILES[0]), View::Elevation);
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
