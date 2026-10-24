//! The elevation-profile strip: elevation over travelled distance, climbs
//! coloured by steepness, with a playhead for the ride's position and a hover
//! readout.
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

    // --- the coloured profile, one column per pixel -------------------------
    let columns = plot.width().max(1.0) as usize;
    for column in 0..columns {
        let frac = (column as f32 + 0.5) / columns as f32;
        let Some(reading) = profile.at_distance(frac as f64 * total) else {
            continue;
        };
        let x = plot.min.x + frac * plot.width();
        let y = y_of(reading.elevation_m);
        let color = gradient_color(steepness(reading.gradient_pct, steep_max_pct));
        painter.rect_filled(
            Rect::from_min_max(pos2(x, y), pos2(x + 1.0, plot.max.y)),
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
        current.push(pos2(x_of(sample.distance_m), y_of(sample.elevation_m)));
    }
    if current.len() >= 2 {
        painter.add(Shape::line(
            current,
            Stroke::new(1.0, Color32::from_gray(200)),
        ));
    }

    // --- labels -------------------------------------------------------------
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
            painter.circle_filled(pos2(x, y_of(reading.elevation_m)), 4.0, PLAYHEAD_COLOR);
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
            painter.circle_filled(pos2(x, y_of(reading.elevation_m)), 3.0, Color32::WHITE);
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
