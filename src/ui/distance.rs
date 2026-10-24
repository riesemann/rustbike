//! The distance bar: what a ride on a training profile shows in place of a map.
//!
//! A profile's track is a straight line with no place behind it, so a map would be a picture of
//! nothing. What the rider wants instead is the session in its plainest form: how far along it is,
//! where the kilometres fall, where the finish is — and, once a reference ride exists on the same
//! profile, where *that* ride was when this one was here. The ghost a route ride gets as a ring on
//! the map is the same idea, drawn on a line instead of on the ground.

use egui::{Align2, Color32, FontId, Rect, Stroke};

use crate::units::Units;

/// The road the ride runs along, and the ticks on it.
const ROAD: Color32 = Color32::from_rgb(58, 62, 70);
const TICK: Color32 = Color32::from_gray(150);
/// The arrow that means "you": the map's own marker blue, so "where I am" is one signal in both
/// views.
const YOU: Color32 = Color32::from_rgb(25, 70, 210);
/// What the ghost's ring is cased in, so it reads on the road the same way it reads on the map.
const CASING: Color32 = Color32::from_rgba_premultiplied(215, 215, 215, 215);

const BAR_H: f32 = 22.0;
const SIDE_M: f32 = 46.0;
/// Two labels closer than this run into each other, so every other one is dropped.
const LABEL_GAP_PX: f32 = 46.0;

/// What the bar draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub total_m: f64,
    /// How far this ride has come.
    pub position_m: f64,
    /// Where the reference ride was at this moment, when there is one.
    pub ghost_m: Option<f64>,
    pub units: Units,
    /// The route's own colour (`[map] route_color`), so the ghost is the same colour here as it is
    /// on the map.
    pub route_color: Color32,
}

/// The spacing of the labelled ticks: the round distance — 200 m, then 1, 2, 5, 10, 20, 50 km —
/// whose count comes closest to ten labels. So a 5 km session and a 100 km session both read at a
/// glance, and the numbers stay round.
pub fn tick_step_m(total_m: f64) -> f64 {
    const CANDIDATES: [f64; 8] = [
        200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0, 50_000.0,
    ];
    if !total_m.is_finite() || total_m <= 0.0 {
        return 1_000.0;
    }
    let mut best = CANDIDATES[0];
    let mut best_miss = f64::INFINITY;
    for step in CANDIDATES {
        let labels = total_m / step;
        let miss = (labels - 10.0).abs();
        if miss < best_miss {
            best_miss = miss;
            best = step;
        }
    }
    best
}

/// Where along the bar a distance sits, `0..=1`. A distance past the end stays at the end: a ride
/// that ran over its own route — or a reference that finished before this ride did — has nowhere
/// further to point.
pub fn fraction(at_m: f64, total_m: f64) -> f32 {
    if !total_m.is_finite() || total_m <= 0.0 || !at_m.is_finite() {
        return 0.0;
    }
    (at_m / total_m).clamp(0.0, 1.0) as f32
}

/// Draw the bar into the space it is given. The rider's arrow is drawn last, so a ghost that has
/// been overtaken never hides where the rider is.
pub fn show(ui: &mut egui::Ui, bar: &Bar) {
    let area = ui.available_rect_before_wrap();
    let painter = ui.painter_at(area);

    let left = area.min.x + SIDE_M;
    let right = area.max.x - SIDE_M;
    let y = area.center().y;
    if right - left < 80.0 {
        return; // no room for a line, let alone the numbers
    }
    let track = Rect::from_min_max(
        egui::pos2(left, y - BAR_H / 2.0),
        egui::pos2(right, y + BAR_H / 2.0),
    );
    painter.rect_filled(track, 6.0, ROAD);

    // The kilometres. The step comes from the profile's length, the labels are thinned out when the
    // ticks end up too close for their text.
    let step = tick_step_m(bar.total_m);
    let step_px = (right - left) * (step / bar.total_m).min(1.0) as f32;
    let every = ((LABEL_GAP_PX / step_px.max(1.0)).ceil() as usize).max(1);
    let mut at = 0.0;
    let mut index = 0usize;
    while at <= bar.total_m + 1e-6 {
        let x = left + (right - left) * fraction(at, bar.total_m);
        painter.line_segment(
            [egui::pos2(x, track.min.y), egui::pos2(x, track.max.y)],
            Stroke::new(1.0, TICK),
        );
        if index.is_multiple_of(every) && at > 0.0 && at < bar.total_m {
            painter.text(
                egui::pos2(x, track.max.y + 4.0),
                Align2::CENTER_TOP,
                format!("{:.0}", at / 1000.0),
                FontId::proportional(12.0),
                TICK,
            );
        }
        at += step;
        index += 1;
    }

    // The finish: a heavier tick and the word for it.
    painter.line_segment(
        [
            egui::pos2(right, track.min.y - 6.0),
            egui::pos2(right, track.max.y + 6.0),
        ],
        Stroke::new(2.0, TICK),
    );
    painter.text(
        egui::pos2(right, track.min.y - 8.0),
        Align2::CENTER_BOTTOM,
        "finish",
        FontId::proportional(12.0),
        TICK,
    );

    // The reference ride, in the route's own colour, cased so it reads on the road.
    if let Some(ghost_m) = bar.ghost_m {
        let x = left + (right - left) * fraction(ghost_m, bar.total_m);
        painter.circle_stroke(egui::pos2(x, y), 7.0, Stroke::new(4.0, CASING));
        painter.circle_stroke(egui::pos2(x, y), 7.0, Stroke::new(2.0, bar.route_color));
    }

    // The rider: an arrow standing on the road, and the two numbers that say where that is.
    let x = left + (right - left) * fraction(bar.position_m, bar.total_m);
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(x, y - 12.0),
            egui::pos2(x - 7.0, y + 6.0),
            egui::pos2(x + 7.0, y + 6.0),
        ],
        YOU,
        Stroke::new(1.0, CASING),
    ));
    let ridden = bar.units.format_distance(bar.position_m);
    let total = bar.units.format_distance(bar.total_m);
    let to_go = bar
        .units
        .format_distance((bar.total_m - bar.position_m).max(0.0));
    painter.text(
        egui::pos2(area.min.x, y),
        Align2::LEFT_CENTER,
        format!("{ridden} / {total}"),
        FontId::proportional(15.0),
        Color32::from_gray(225),
    );
    painter.text(
        egui::pos2(area.max.x, y),
        Align2::RIGHT_CENTER,
        format!("{to_go} to go"),
        FontId::proportional(15.0),
        Color32::from_gray(225),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of the bar, drawn through a bare `egui::Context` — no window, no GPU.
    fn draw(bar: &Bar) -> egui::FullOutput {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(900.0, 400.0),
                )),
                ..Default::default()
            },
            |ui| show(ui, bar),
        );
        output.textures_delta.clear();
        output
    }

    fn bar(ghost_m: Option<f64>) -> Bar {
        Bar {
            total_m: 20_000.0,
            position_m: 5_000.0,
            ghost_m,
            units: Units::Metric,
            route_color: Color32::from_rgb(230, 60, 60),
        }
    }

    /// The ticks are round distances, about ten of them, whatever the session's length.
    #[test]
    fn the_ticks_are_round_and_about_ten_of_them() {
        assert_eq!(tick_step_m(5_000.0), 500.0);
        assert_eq!(tick_step_m(20_000.0), 2_000.0);
        assert_eq!(tick_step_m(40_000.0), 5_000.0);
        assert_eq!(tick_step_m(100_000.0), 10_000.0);
        assert_eq!(tick_step_m(1_000.0), 200.0);
        for total in [5_000.0, 10_000.0, 20_000.0, 40_000.0, 100_000.0] {
            let labels = total / tick_step_m(total);
            assert!(
                (5.0..=20.0).contains(&labels),
                "{total} km gives {labels} labels"
            );
        }
        // A nonsense length does not make a nonsense step.
        assert_eq!(tick_step_m(0.0), 1_000.0);
        assert_eq!(tick_step_m(f64::NAN), 1_000.0);
    }

    /// A distance sits where it should, and anything past the end stays at the end.
    #[test]
    fn a_position_maps_onto_the_bar_and_clamps_at_its_ends() {
        assert_eq!(fraction(0.0, 20_000.0), 0.0);
        assert_eq!(fraction(5_000.0, 20_000.0), 0.25);
        assert_eq!(fraction(20_000.0, 20_000.0), 1.0);
        assert_eq!(fraction(30_000.0, 20_000.0), 1.0, "past the end is the end");
        assert_eq!(fraction(-5.0, 20_000.0), 0.0);
        assert_eq!(
            fraction(5_000.0, 0.0),
            0.0,
            "a route of nothing has no position"
        );
    }

    /// The bar paints its road and its ticks, and the ghost appears exactly when there is one — the
    /// ring is the one circle shape in the picture, and where the map draws it for a route ride, the
    /// bar draws it for a profile.
    #[test]
    fn the_ghost_is_drawn_only_when_there_is_one() {
        let without = draw(&bar(None));
        let with = draw(&bar(Some(5_000.0)));
        let circles = |output: &egui::FullOutput| {
            output
                .shapes
                .iter()
                .filter(|clipped| matches!(clipped.shape, egui::Shape::Circle(_)))
                .count()
        };
        assert_eq!(circles(&without), 0, "no reference, no ring");
        assert!(circles(&with) >= 2, "the ring is drawn cased and coloured");
        assert!(
            !without.shapes.is_empty(),
            "the road and the ticks are painted"
        );
    }
}
