//! The pictogram in front of a choice on the home screen: one per surface, one per view.
//!
//! **Painted, and not a font, not an image.** egui's default font set has no glyph for a road, a stone or a
//! mountain — the same reason the route marker and the glider's triangle are shapes — and an SVG would drag
//! a whole vector rasterizer (`resvg`, seven crates) into the binary to draw seven lines. A drawing also
//! takes its size and its colour from the chip it stands in, and stays sharp at every `text_scale`.
//!
//! Two rules the set follows, both because a chip's icon is about eighteen pixels tall:
//!
//! * **A silhouette, not detail.** At that size a reader sees the outline, not the lines inside it. So the
//!   three surfaces are a road band, a scatter of stones and a mountain profile, and no two of the seven
//!   share a silhouette — which is also the test that guards the set.
//! * **One colour, and it comes from the chip.** Nothing here has a colour of its own: the ink is handed in
//!   by [`super::style::chip`], which takes it from egui's own button visuals — the ink the chip's *label*
//!   is drawn in, whatever style that page runs under — and a chip that cannot be pressed is faded along
//!   with the drawing inside it.
//!
//! Geometry is written in the icon's own square — `(0, 0)` its top left, `(1, 1)` its bottom right — with
//! the pen width as a share of the side, so one drawing serves every size.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

use crate::config::{SurfaceKind, View};

/// The pen width of a drawing, as a share of the icon's side.
const LINE: f32 = 0.085;
/// The floor under it: a pen that scales with the box would thin out to nothing at a small `text_scale`,
/// and an icon that is one pixel of grey is not an icon.
const LINE_LEAST: f32 = 1.0;

/// The pictogram of a **surface**, into `rect` and in the `ink` of the chip it stands in.
pub fn surface(painter: &Painter, rect: Rect, ink: Color32, kind: SurfaceKind) {
    let ink = Ink::new(painter, rect, ink);
    match kind {
        SurfaceKind::Street => street(&ink),
        SurfaceKind::Gravel => gravel(&ink),
        SurfaceKind::Mtb => mtb(&ink),
    }
}

/// The pictogram of a **view**, in the same square and the same ink as [`surface`].
pub fn view(painter: &Painter, rect: Rect, ink: Color32, view: View) {
    let ink = Ink::new(painter, rect, ink);
    match view {
        View::Map => pin(&ink),
        View::Line => distance(&ink),
        View::Arcade => arcade(&ink),
        View::Glider => glider(&ink),
    }
}

/// A road: two edges with a broken centre line between them — the made surface.
fn street(ink: &Ink) {
    ink.line((0.08, 0.24), (0.92, 0.24));
    ink.line((0.08, 0.76), (0.92, 0.76));
    for x in [0.18_f32, 0.44, 0.70] {
        ink.line((x, 0.50), (x + 0.14, 0.50));
    }
}

/// Gravel: loose stones of different sizes. A scatter reads as "not made" at a glance, where any texture
/// drawn inside a band would be a smudge at this size.
fn gravel(ink: &Ink) {
    for (x, y, radius) in [
        (0.26, 0.32, 0.115),
        (0.57, 0.25, 0.080),
        (0.79, 0.42, 0.120),
        (0.37, 0.63, 0.100),
        (0.66, 0.72, 0.075),
        (0.17, 0.57, 0.065),
        (0.86, 0.66, 0.060),
    ] {
        ink.disc((x, y), radius);
    }
}

/// MTB: two peaks with a valley between them — terrain, as the profile line this app already draws for a
/// route. Deliberately **not** one triangle: that is the glider's silhouette.
fn mtb(ink: &Ink) {
    ink.polyline(&[
        (0.05, 0.86),
        (0.30, 0.32),
        (0.48, 0.60),
        (0.70, 0.20),
        (0.95, 0.86),
    ]);
}

/// The map: a pin — a ring with the point below it, which is the one glyph that reads as "a place" at any size.
fn pin(ink: &Ink) {
    const RING: (f32, f32) = (0.5, 0.38);
    const RADIUS: f32 = 0.23;
    ink.ring(RING, RADIUS);
    // The two flanks leave the ring where a 45° tangent would: the outline of the pin continues the circle
    // instead of meeting it at a corner.
    let flank = RADIUS * 0.707;
    ink.line((RING.0 - flank, RING.1 + flank), (0.5, 0.90));
    ink.line((RING.0 + flank, RING.1 + flank), (0.5, 0.90));
    ink.disc(RING, 0.075);
}

/// The distance bar: the ride as one line with its kilometres on it, and the finish at the end of it.
fn distance(ink: &Ink) {
    ink.line((0.08, 0.60), (0.70, 0.60));
    for x in [0.28_f32, 0.48] {
        ink.line((x, 0.44), (x, 0.76));
    }
    ink.line((0.74, 0.14), (0.74, 0.88));
    ink.solid(&[(0.74, 0.16), (0.74, 0.44), (0.94, 0.30)]);
}

/// The arcade floor: the road running out of the picture to its vanishing point, with the sun on the horizon.
fn arcade(ink: &Ink) {
    ink.line((0.06, 0.47), (0.94, 0.47));
    ink.disc((0.5, 0.28), 0.130);
    ink.line((0.08, 0.90), (0.5, 0.47));
    ink.line((0.92, 0.90), (0.5, 0.47));
}

/// The glider: the view's own triangle, nose tipped up by a climb — the reference is still the best pictogram.
fn glider(ink: &Ink) {
    ink.solid(&[(0.86, 0.42), (0.14, 0.265), (0.14, 0.735)]);
}

/// A painter, the square it draws in, and the pen: everything a drawing here needs.
struct Ink<'a> {
    painter: &'a Painter,
    rect: Rect,
    ink: Color32,
    pen: f32,
}

impl<'a> Ink<'a> {
    fn new(painter: &'a Painter, rect: Rect, ink: Color32) -> Self {
        let side = rect.width().min(rect.height());
        Self {
            painter,
            rect,
            ink,
            pen: (side * LINE).max(LINE_LEAST),
        }
    }

    /// A point of the drawing: `(0, 0)` top left, `(1, 1)` bottom right of the icon's square.
    fn at(&self, x: f32, y: f32) -> Pos2 {
        egui::pos2(
            self.rect.left() + self.rect.width() * x,
            self.rect.top() + self.rect.height() * y,
        )
    }

    /// The side of the square, for the radii that are shares of it.
    fn side(&self) -> f32 {
        self.rect.width().min(self.rect.height())
    }

    fn line(&self, from: (f32, f32), to: (f32, f32)) {
        self.painter.line_segment(
            [self.at(from.0, from.1), self.at(to.0, to.1)],
            Stroke::new(self.pen, self.ink),
        );
    }

    /// An **open** run of lines. Open on purpose: the mountain outline is not a convex polygon, and
    /// `Shape::convex_polygon` would draw a shape it is not.
    fn polyline(&self, points: &[(f32, f32)]) {
        let points: Vec<Pos2> = points.iter().map(|(x, y)| self.at(*x, *y)).collect();
        self.painter
            .add(Shape::line(points, Stroke::new(self.pen, self.ink)));
    }

    /// A filled disc: the eye finds a dot at a size where a line is already a smudge.
    fn disc(&self, at: (f32, f32), radius: f32) {
        self.painter
            .circle_filled(self.at(at.0, at.1), self.side() * radius, self.ink);
    }

    /// A disc's outline, for the shapes that have to be hollow to stay readable (the map's pin).
    fn ring(&self, at: (f32, f32), radius: f32) {
        self.painter.circle_stroke(
            self.at(at.0, at.1),
            self.side() * radius,
            Stroke::new(self.pen, self.ink),
        );
    }

    /// A filled shape — the two drawings that are solid rather than drawn (the flag, the glider).
    fn solid(&self, points: &[(f32, f32)]) {
        self.painter.add(Shape::convex_polygon(
            points.iter().map(|(x, y)| self.at(*x, *y)).collect(),
            self.ink,
            Stroke::NONE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The box of an ordinary chip icon, in points: a `CONTROL_PT` (18) chip at `text_scale` 1.
    const SIDE: f32 = 18.0;
    /// An ink that is none of the theme's tones: what is under test is the drawing, not the colour it arrives
    /// in.
    const INK: Color32 = Color32::from_rgb(0, 240, 255);

    /// The seven drawings, by the name the config and the chips use them with.
    fn the_seven() -> Vec<&'static str> {
        SurfaceKind::ALL
            .iter()
            .map(|kind| kind.as_str())
            .chain(View::ALL.iter().map(|view| view.as_str()))
            .collect()
    }

    /// Draw one of the seven by name.
    fn draw(name: &str, painter: &Painter, rect: Rect, ink: Color32) {
        if let Some(kind) = SurfaceKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == name)
        {
            surface(painter, rect, ink, kind);
        } else if let Some(only) = View::ALL.into_iter().find(|view| view.as_str() == name) {
            view(painter, rect, ink, only);
        } else {
            panic!("no drawing is named {name}");
        }
    }

    /// Draw one of the seven on its own, and hand back the box it was given and what it painted.
    fn painted_at(name: &str, side: f32) -> (Rect, Vec<Shape>) {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 200.0));
        let mut boxed = Rect::NOTHING;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(area),
                ..Default::default()
            },
            |ui| {
                let rect = Rect::from_center_size(area.center(), egui::vec2(side, side));
                boxed = rect;
                draw(name, ui.painter(), rect, INK);
            },
        );
        output.textures_delta.clear();
        let shapes = output
            .shapes
            .into_iter()
            .map(|clipped| clipped.shape)
            .collect();
        (boxed, shapes)
    }

    fn painted(name: &str) -> (Rect, Vec<Shape>) {
        painted_at(name, SIDE)
    }

    /// The colour a shape was drawn in.
    fn colour_of(shape: &Shape) -> Option<Color32> {
        /// A path carries its stroke colour as a [`egui::epaint::ColorMode`], because a path can be stroked
        /// with a gradient; these drawings only ever stroke in one solid colour.
        fn solid(mode: &egui::epaint::ColorMode) -> Option<Color32> {
            match mode {
                egui::epaint::ColorMode::Solid(colour) => Some(*colour),
                _ => None,
            }
        }
        match shape {
            Shape::Circle(circle) if circle.fill != Color32::TRANSPARENT => Some(circle.fill),
            Shape::Circle(circle) => Some(circle.stroke.color),
            Shape::LineSegment { stroke, .. } => Some(stroke.color),
            Shape::Path(path) if path.fill != Color32::TRANSPARENT => Some(path.fill),
            Shape::Path(path) => solid(&path.stroke.color),
            _ => None,
        }
    }

    /// What every drawing has to do, whether it is a surface or a view: leave a mark in the colour it was
    /// handed, stay inside the square it was given, and reach into most of that square — an icon is a drawing
    /// that fills its box, not a mark in one corner.
    #[test]
    fn every_drawing_fills_its_box_and_wears_the_ink_it_was_handed() {
        for name in the_seven() {
            let (rect, shapes) = painted(name);
            assert!(!shapes.is_empty(), "{name} paints nothing at all");
            let covered = shapes.iter().fold(Rect::NOTHING, |all, shape| {
                all.union(shape.visual_bounding_rect())
            });
            assert!(
                covered.width() >= SIDE * 0.4 && covered.height() >= SIDE * 0.4,
                "{name} is a mark in a corner rather than a drawing: {covered:?}"
            );
            for shape in &shapes {
                assert_eq!(
                    colour_of(shape),
                    Some(INK),
                    "{name} was drawn in a colour of its own: {shape:?}"
                );
                let drawn = shape.visual_bounding_rect();
                // Half a pen of slack, and no more: the outline itself has to be inside the box, or a chip
                // would paint over its own edge.
                assert!(
                    rect.expand(LINE_LEAST / 2.0).contains_rect(drawn),
                    "{name} draws outside its box: {drawn:?} in {rect:?}"
                );
            }
        }
    }

    /// No two of the seven share a silhouette — the one property that makes them worth having at eighteen
    /// pixels, and the one a copy-paste mistake destroys silently.
    #[test]
    fn no_two_drawings_are_the_same() {
        let mut seen: Vec<(String, String)> = Vec::new();
        for name in the_seven() {
            let (_, shapes) = painted(name);
            let drawing = format!("{shapes:?}");
            for (other, form) in &seen {
                assert!(form != &drawing, "{name} is drawn exactly like {other}");
            }
            // A drawing that filled its whole box would read as a plate rather than as a pictogram.
            let covered = shapes.iter().fold(Rect::NOTHING, |all, shape| {
                all.union(shape.visual_bounding_rect())
            });
            assert!(
                covered.width() < SIDE && covered.height() < SIDE,
                "{name} fills its whole box: {covered:?}"
            );
            seen.push((name.to_string(), drawing));
        }
    }

    /// The drawing follows the box it is given, because the box follows `text_scale`: same shape, twice the
    /// size, twice the drawing.
    #[test]
    fn a_drawing_grows_with_its_box() {
        for name in the_seven() {
            let (small, small_shapes) = painted_at(name, SIDE);
            let (large, large_shapes) = painted_at(name, SIDE * 2.0);
            assert!(
                (large.width() / small.width() - 2.0).abs() < 0.001,
                "{name} was not asked for twice the box"
            );
            let spread = |shapes: &[Shape]| {
                shapes
                    .iter()
                    .fold(Rect::NOTHING, |all, shape| {
                        all.union(shape.visual_bounding_rect())
                    })
                    .width()
            };
            let ratio = spread(&large_shapes) / spread(&small_shapes);
            assert!(
                (ratio - 2.0).abs() < 0.15,
                "{name} does not scale with its box: {ratio} of twice the size"
            );
        }
    }

    /// The three surfaces are told apart by their silhouette at chip size, and so are the four views: this
    /// walks the pairings a rider sees in one row and asks that no two of them cover the same shape.
    #[test]
    fn the_three_surfaces_and_the_four_views_each_look_different() {
        for row in [
            SurfaceKind::ALL
                .iter()
                .map(|k| k.as_str())
                .collect::<Vec<_>>(),
            View::ALL.iter().map(|v| v.as_str()).collect::<Vec<_>>(),
        ] {
            for (index, name) in row.iter().enumerate() {
                let (_, mine) = painted(name);
                for other in row.iter().skip(index + 1) {
                    let (_, theirs) = painted(other);
                    assert_ne!(
                        format!("{mine:?}"),
                        format!("{theirs:?}"),
                        "{name} and {other} are in the same row and drawn the same way"
                    );
                }
            }
        }
    }
}
