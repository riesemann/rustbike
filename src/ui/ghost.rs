//! The reference ride's marker: **one** ring, drawn in one place.
//!
//! A ride that is compared with an earlier one on the same route shows that ride as a **ring** in the
//! route's own colour, in every view that can draw a position: the map (where the route is a place), the
//! distance bar (where a training profile is a line) and the profile strip (where the route is a shape
//! over distance). One shape and one colour, so "the ride I am chasing" is one signal wherever it is
//! drawn — and a ring rather than a second arrow, because the arrow is *you* (it points where you are
//! going) while the reference is a position and nothing else.
//!
//! The pale casing is what keeps the ring a ring wherever it sits: on the map's route line, on the bar's
//! road, or on a column of the profile's gradient ramp. The rider's own arrow is cased in the same tone,
//! so the two marks are read the same way.

use egui::{Color32, Painter, Pos2, Stroke};

/// The casing, i.e. what the ring and the rider's arrow sit in. Identical to
/// `Color32::from_white_alpha(215)`, written as one value so the three views cannot drift apart.
pub const CASING: Color32 = Color32::from_rgba_premultiplied(215, 215, 215, 215);

/// The casing's width, and the ring's own on top of it.
const CASING_W: f32 = 4.0;
const RING_W: f32 = 2.0;

/// Draw the reference ride at `centre`: its casing first, then the route's colour on top of it.
///
/// `radius` belongs to the caller, because the three views are not the same size — the map draws the
/// largest ring and the HUD's strip the smallest — while the shape and the pair of strokes are the same.
pub fn ring(painter: &Painter, centre: Pos2, radius: f32, route_color: Color32) {
    painter.circle_stroke(centre, radius, Stroke::new(CASING_W, CASING));
    painter.circle_stroke(centre, radius, Stroke::new(RING_W, route_color));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame drawn through a bare `egui::Context` — no window, no GPU.
    fn draw(radius: f32) -> egui::FullOutput {
        let ctx = crate::ui::style::headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(200.0, 100.0),
                )),
                ..Default::default()
            },
            |ui| {
                ring(
                    &ui.painter().clone(),
                    egui::pos2(100.0, 50.0),
                    radius,
                    Color32::from_rgb(230, 60, 60),
                )
            },
        );
        // The deltas belong to the caller in the real app; here there is no renderer, so they are
        // dropped on purpose — the same line every drawing test in this app has.
        output.textures_delta.clear();
        output
    }

    /// Every circle the ring paints, as `(radius, stroke width, colour)` — the shape a test can argue
    /// about without knowing the constants that put it there.
    fn circles(output: &egui::FullOutput) -> Vec<(f32, f32, Color32)> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Circle(circle) => {
                    Some((circle.radius, circle.stroke.width, circle.stroke.color))
                }
                _ => None,
            })
            .collect()
    }

    /// The ring is **two** strokes: the pale casing under the route's own colour, both at the caller's
    /// radius and centred on the same point — a ring, not a filled dot.
    #[test]
    fn the_ring_is_a_casing_with_the_routes_colour_over_it() {
        let output = draw(7.0);
        let circles = circles(&output);
        assert_eq!(circles.len(), 2, "{circles:?}");
        assert_eq!(circles[0].0, 7.0, "the casing takes the caller's radius");
        assert_eq!(circles[1].0, 7.0, "and so does the colour on top of it");
        assert_eq!(circles[0].2, CASING);
        assert_eq!(circles[1].2, Color32::from_rgb(230, 60, 60));
        assert!(
            circles[0].1 > circles[1].1,
            "the casing has to be the wider stroke, or the ring has no rim: {circles:?}"
        );
    }

    /// The caller's radius is the only thing that changes between the three views.
    #[test]
    fn the_radius_is_the_callers() {
        for radius in [4.0, 7.0, 7.5] {
            let circles = circles(&draw(radius));
            assert!(
                circles.iter().all(|(r, _, _)| (*r - radius).abs() < 1e-6),
                "{radius}: {circles:?}"
            );
        }
    }
}
