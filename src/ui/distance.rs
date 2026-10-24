//! The distance bar: what a ride on a training profile shows in place of a map.
//!
//! A profile's track is a straight line with no place behind it, so a map would be a picture of
//! nothing. What the rider wants instead is the session in its plainest form: how far along it is,
//! where the kilometres fall, where the finish is — and, once a reference ride exists on the same
//! profile, where *that* ride was when this one was here. The ghost a route ride gets as a ring on
//! the map is the same idea, drawn on a line instead of on the ground. The rider's arrow and the
//! ghost's ring both stand *above* the line with their tips on it, so the line and its kilometres
//! stay the readable part and "where I am" is what pokes out over the top.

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
/// The rider's arrow and the ghost's ring hang **above** the line, with the arrow's tip on it: the
/// line and the kilometres under it stay readable, and "where I am" is the one thing poking out
/// over the top.
const MARK_H: f32 = 14.0;
const MARK_W: f32 = 7.0;
/// The ghost's ring, standing on the line the way the arrow does.
const RING_R: f32 = 7.0;
/// The kilometre captions hang under the line with this much air, at a size meant to be read off the
/// bike rather than from the screen's edge — the bar's job is to be legible while pedalling.
const LABEL_GAP: f32 = 10.0;
const LABEL_SIZE: f32 = 17.0;
/// A caption smaller than this is not worth reading off the bike, and this number has drifted down
/// before — so it is checked where it is written rather than in a test that has to be remembered.
const _: () = assert!(
    LABEL_SIZE >= 15.0,
    "the kilometre captions have to be readable from the bike"
);
/// The two numbers at the sides — what is ridden of what total on the left, what is left on the
/// right. They share the captions' baseline under the line and are the biggest thing on the bar
/// after the arrow, because they are what a rider reads with one glance down.
const SIDE_SIZE: f32 = 20.0;
/// A caption smaller than this is not worth reading off the bike, and this number has drifted down
/// before — so it is checked where it is written rather than in a test that has to be remembered.
const _: () = assert!(
    SIDE_SIZE >= 18.0,
    "the side numbers have to be readable from the bike"
);
/// Two labels closer than this run into each other, so every other one is dropped. Kept in step with
/// the caption size: bigger numbers need more room between them.
const LABEL_GAP_PX: f32 = LABEL_SIZE * 3.2;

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
    // The line sits where it puts what is drawn *around* its middle: the marker's height above it,
    // and the road with the captions below it. Worked out from the pieces rather than nudged by eye,
    // so it stays centred in whatever space the ride view hands over if any of them changes.
    let above = MARK_H;
    let below = BAR_H + LABEL_GAP + SIDE_SIZE;
    let y = area.center().y - (below - above) / 2.0 + BAR_H / 2.0;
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
                egui::pos2(x, track.max.y + LABEL_GAP),
                Align2::CENTER_TOP,
                format!("{:.0}", at / 1000.0),
                FontId::proportional(LABEL_SIZE),
                TICK,
            );
        }
        at += step;
        index += 1;
    }

    // The finish: a heavier tick, and its word under the line where the kilometres are — above the
    // line is the marker's side now.
    painter.line_segment(
        [
            egui::pos2(right, track.min.y - 6.0),
            egui::pos2(right, track.max.y + 6.0),
        ],
        Stroke::new(2.0, TICK),
    );
    painter.text(
        egui::pos2(right, track.max.y + LABEL_GAP),
        Align2::CENTER_TOP,
        "finish",
        FontId::proportional(LABEL_SIZE),
        TICK,
    );

    // The reference ride, in the route's own colour, cased so it reads wherever it stands. It hangs
    // over the line the way the rider's arrow does, so the two are read the same way — and when the
    // two coincide, the arrow is drawn on top of it.
    let line = track.min.y;
    if let Some(ghost_m) = bar.ghost_m {
        let x = left + (right - left) * fraction(ghost_m, bar.total_m);
        let ring = egui::pos2(x, line - RING_R - 1.0);
        painter.circle_stroke(ring, RING_R, Stroke::new(4.0, CASING));
        painter.circle_stroke(ring, RING_R, Stroke::new(2.0, bar.route_color));
    }

    // The rider: an arrow with its tip on the line, pointing down at where the ride is, and the two
    // numbers that say where that is.
    let x = left + (right - left) * fraction(bar.position_m, bar.total_m);
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(x, line),
            egui::pos2(x - MARK_W, line - MARK_H),
            egui::pos2(x + MARK_W, line - MARK_H),
        ],
        YOU,
        Stroke::new(1.0, CASING),
    ));
    let ridden = bar.units.format_distance(bar.position_m);
    let total = bar.units.format_distance(bar.total_m);
    // What is left, without the words: the numbers are the bar's own language, and "to go" was one
    // more thing to read while pedalling.
    let left_to_ride = bar
        .units
        .format_distance((bar.total_m - bar.position_m).max(0.0));
    // Under the line with the kilometre captions, on the same baseline: the line and the space above
    // it belong to the marker, everything a rider reads sits together below it.
    painter.text(
        egui::pos2(area.min.x, track.max.y + LABEL_GAP),
        Align2::LEFT_TOP,
        format!("{ridden} / {total}"),
        FontId::proportional(SIDE_SIZE),
        Color32::from_gray(225),
    );
    painter.text(
        egui::pos2(area.max.x, track.max.y + LABEL_GAP),
        Align2::RIGHT_TOP,
        left_to_ride,
        FontId::proportional(SIDE_SIZE),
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

    /// The road, found by its colour — the one filled band the bar paints.
    fn road_rect(output: &egui::FullOutput) -> Rect {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Rect(rect) if rect.fill == ROAD => Some(rect.rect),
                _ => None,
            })
            .expect("the road is painted")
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

    /// The rider's arrow stands above the line with its single tip touching it: the line itself
    /// stays clear, and the direction of travel is read at a glance.
    #[test]
    fn the_marker_stands_above_the_line_and_points_down_at_it() {
        let output = draw(&bar(None));
        let road = road_rect(&output);
        let arrow = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path) if path.points.len() == 3 && path.fill == YOU => {
                    Some(path.points.clone())
                }
                _ => None,
            })
            .expect("the rider's arrow is painted");

        let lowest =
            arrow.iter().copied().fold(
                arrow[0],
                |low, point| if point.y > low.y { point } else { low },
            );
        assert!(
            (lowest.y - road.min.y).abs() < 0.5,
            "the tip sits on the line: {lowest:?} vs the line at {}",
            road.min.y
        );
        assert_eq!(
            arrow.iter().filter(|point| point.y < lowest.y).count(),
            2,
            "one tip, two corners above it: {arrow:?}"
        );
        assert!(
            arrow.iter().all(|point| point.y <= road.min.y + 0.5),
            "the whole arrow is above the line: {arrow:?}"
        );
    }

    /// The ghost's ring hangs over the line too, standing on it rather than lying on the road.
    #[test]
    fn the_ghost_ring_stands_above_the_line() {
        let output = draw(&bar(Some(3_000.0)));
        let road = road_rect(&output);
        let ring = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) if circle.radius >= 6.0 => Some(circle),
                _ => None,
            })
            .expect("the ring is painted");

        assert!(
            ring.center.y < road.min.y,
            "the ring is above the line: {:?} vs {}",
            ring.center,
            road.min.y
        );
        let bottom = ring.center.y + ring.radius;
        assert!(
            (bottom - road.min.y).abs() < 2.0,
            "and it stands on it, not floating: bottom at {bottom}, line at {}",
            road.min.y
        );
    }

    /// **Every** word on the bar sits under the line — the kilometre captions and the two numbers at
    /// the sides alike. The space over the line belongs to the marker, and this is an invariant, not a
    /// check of the captions that happened to exist when it was written: it walks all the text the
    /// bar paints, against the *drawn* road rather than the constant, so anything added above the
    /// line fails here.
    #[test]
    fn nothing_textual_sits_on_or_above_the_line() {
        let output = draw(&bar(Some(3_000.0)));
        let road = road_rect(&output);
        let lines: Vec<(f32, Rect)> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.job.sections[0].format.font_id.size,
                    text.visual_bounding_rect(),
                )),
                _ => None,
            })
            .collect();

        assert!(lines.len() >= 4, "the bar writes its numbers: {lines:?}");
        for (size, drawn) in &lines {
            assert!(
                drawn.min.y >= road.max.y + 8.0,
                "text at {drawn:?} ({size} px) crowds the line (its bottom is {})",
                road.max.y
            );
        }
        // The two families are the ones the code says, and both are readable from the bike.
        assert!(
            lines.iter().any(|(size, _)| *size == LABEL_SIZE),
            "the kilometre captions: {lines:?}"
        );
        assert!(
            lines.iter().any(|(size, _)| *size == SIDE_SIZE),
            "the side numbers: {lines:?}"
        );
    }

    /// What the bar draws hangs around the middle of the space it was given — the marker above the
    /// line, the road and the captions below it — so it does not read as having slid off the centre.
    /// The check is on everything the bar painted, so it follows the drawing rather than the sum I
    /// did in my head when I placed the line.
    #[test]
    fn the_whole_bar_sits_in_the_middle_of_its_space() {
        let output = draw(&bar(None));
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 400.0));
        let drawn = output
            .shapes
            .iter()
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .filter(|rect| rect.is_positive())
            .fold(Rect::NOTHING, |all, rect| all.union(rect));

        let centre = drawn.center().y;
        assert!(
            (centre - area.center().y).abs() < 3.0,
            "the bar's middle is at {centre}, the space's at {}",
            area.center().y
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
