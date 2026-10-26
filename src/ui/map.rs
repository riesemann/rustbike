//! The map widget: state (centre/zoom), input handling and drawing.
//!
//! This is the reusable core of the demo. `show()` takes the current
//! [`MapState`], pulls tiles from the [`TileStore`], draws them into the given
//! `Ui` and overlays the GPX route as a polyline — all in screen points, with
//! the Web-Mercator projection from [`crate::geo`].

use egui::{Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};

use crate::config::Map as MapStyle;
use crate::geo::{LatLon, TILE_SIZE, latlon_to_world, tile_range, world_to_latlon};
use crate::route::{Bounds, Route};
use crate::ui::tiles::{TileId, TileStore};

/// Camera state of the map.
#[derive(Clone, Copy, Debug)]
pub struct MapState {
    pub center: LatLon,
    pub zoom: u8,
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// Compass direction drawn at the **top** of the screen, in degrees
    /// clockwise from north. `0` = north up (a normal map); setting it to the
    /// direction of travel gives a navigation view where the track runs upwards.
    pub bearing_up: f64,
    /// Perspective: how far the view is tipped towards the horizon.
    /// the viewport height **above** `center`, which is then drawn at
    /// `anchor_from_top` instead of the middle. `0.0` = flat top-down map (no
    /// perspective at all), which is what a normal map view uses.
    pub tilt: f32,
    /// Where the map centre sits vertically when tilted (fraction from the top
    /// of the viewport). A navigation view puts it low on the screen so more of
    /// the road ahead is visible. Ignored while flat.
    pub anchor_from_top: f32,
    /// Left-over wheel scroll (in notches) that has not yet become a zoom step.
    pub wheel_accum: f32,
    /// Magnification of the **whole** map — tiles, overlay, marker and scale bar
    /// together, around the anchor. Unlike the zoom it does not change which
    /// tiles are loaded, so it makes the view readable from further away without
    /// changing what the map shows. `1.0` = 1:1.
    pub scale: f32,
}

/// Screen points that a point-based wheel delta is divided by to get "notches".
/// A mouse wheel usually reports `Line` deltas (±1 per notch), a trackpad
/// `Point` deltas of a few dozen; this makes the two comparable.
pub const POINTS_PER_NOTCH: f32 = 50.0;

/// Hard cap on zoom levels applied in a single frame, so a fast fling cannot
/// jump from min to max zoom at once.
pub const MAX_STEPS_PER_FRAME: i32 = 2;

impl MapState {
    pub fn new(center: LatLon, zoom: u8, min_zoom: u8, max_zoom: u8) -> Self {
        Self {
            center,
            zoom: zoom.clamp(min_zoom, max_zoom),
            min_zoom,
            max_zoom,
            bearing_up: 0.0,
            tilt: 0.0,
            anchor_from_top: 0.5,
            wheel_accum: 0.0,
            scale: 1.0,
        }
    }

    /// Screen rotation in radians (clockwise on screen, y grows downwards).
    ///
    /// Putting the compass direction `bearing_up` at the top means turning the
    /// drawn map by the negative of that angle.
    pub fn rotation_rad(&self) -> f32 {
        -((self.bearing_up as f32).to_radians())
    }

    /// Pick the largest zoom level at which `bounds` fits into a viewport of
    /// `viewport` points (keeping `padding` points of margin), then centre on
    /// the bounds. This is the standard "zoom to fit" of a slippy map.
    pub fn fit_bounds(&mut self, bounds: Bounds, viewport: Vec2, padding: f32) {
        let avail_w =
            ((viewport.x - 2.0 * padding).max(1.0) / self.scale.clamp(MIN_SCALE, MAX_SCALE)) as f64;
        let avail_h =
            ((viewport.y - 2.0 * padding).max(1.0) / self.scale.clamp(MIN_SCALE, MAX_SCALE)) as f64;

        let mut zoom = self.max_zoom;
        while zoom > self.min_zoom {
            let (x0, y0) = latlon_to_world(LatLon::new(bounds.max_lat, bounds.min_lon), zoom);
            let (x1, y1) = latlon_to_world(LatLon::new(bounds.min_lat, bounds.max_lon), zoom);
            if (x1 - x0).abs() <= avail_w && (y1 - y0).abs() <= avail_h {
                break;
            }
            zoom -= 1;
        }
        self.zoom = zoom;
        self.center = bounds.center();
    }
}

/// What `show()` reports back to the caller.
pub struct MapResponse {
    pub response: Response,
    /// Whether the pointer is over the map.
    pub hovered: bool,
    /// World-pixel (not geographic) size of one screen point at this zoom; kept
    /// for the status line so the numbers on screen are explainable.
    pub tiles_visible: usize,
    /// The user panned the map in this frame (a drag). The app leaves the
    /// navigation view for this: panning means looking around, and the view
    /// would recentre on the next hover anyway.
    pub panned: bool,
    /// The user zoomed the map in this frame. Zooming does **not** leave the
    /// navigation view — it sets its zoom, so the display stays heading-up.
    pub zoomed: bool,
}

/// Colour of the position marker / heading arrow that links the elevation
/// profile to the map.
///
/// The app's blue, and the one place the palette gives it to: [`crate::ui::style::BLUE`]. It keeps its
/// own name here because it says what it marks, not which tone it is.
pub const MARKER_COLOR: Color32 = crate::ui::style::BLUE;

/// Radius of the best ride's ring, and half the thickness of its casing.
///
/// The ring wears the **route's own colour** (see [`route_color`]) — the user asked
/// for it in the same red as the line, so the two read as one thing: this is the best
/// time's line and this is where it was. The white casing is what keeps it legible
/// where it sits on the line itself.
const GHOST_RADIUS: f32 = 7.5;
const GHOST_CASING: f32 = 2.0;

/// What the far edge of a tilted view shows: the ground data stops there, and
/// above it is "sky" rather than a missing tile.
pub const SKY_COLOR: Color32 = Color32::from_rgb(214, 226, 240);

/// Arrow proportions in points.
const ARROW_LENGTH: f32 = 19.0;
const ARROW_HALF_WIDTH: f32 = 9.0;
const ARROW_BACK: f32 = 11.0;

/// A position to highlight on the map, plus the direction of travel there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PositionMarker {
    pub latlon: LatLon,
    /// Direction of travel in degrees clockwise from north, if it is known.
    pub heading_deg: Option<f64>,
}

/// The new map centre after dragging by `drag_delta` screen points at the
/// pointer offset `pointer_offset` (both relative to the view's anchor).
///
/// On a flat map a drag is a constant world shift (the rotation just has to be
/// undone). On a tilted map it is not: the ground compresses towards the
/// horizon, so the same screen distance is a different amount of world up there.
/// This inverse-projects the drag where the pointer actually is, which is what
/// keeps the ground under the cursor glued to it.
pub fn pan_centre(centre: LatLon, view: &View, pointer_offset: Vec2, drag_delta: Vec2) -> LatLon {
    let shift =
        view.offset_to_world(pointer_offset) - view.offset_to_world(pointer_offset + drag_delta);
    let (cx, cy) = latlon_to_world(centre, view.zoom);
    world_to_latlon(cx + shift.x as f64, cy + shift.y as f64, view.zoom)
}

/// Rotate a screen point around a pivot.
///
/// Screen coordinates have y growing downwards, so a positive angle turns
/// clockwise on screen (which is what "turn the map by −heading" assumes).
pub fn rotate_about(pivot: Pos2, p: Pos2, angle_rad: f32) -> Pos2 {
    if angle_rad == 0.0 {
        return p;
    }
    let (sin, cos) = angle_rad.sin_cos();
    let d = p - pivot;
    pos2(
        pivot.x + d.x * cos - d.y * sin,
        pivot.y + d.x * sin + d.y * cos,
    )
}

/// Rotate a direction vector (no translation).
pub fn rotate_vec(v: Vec2, angle_rad: f32) -> Vec2 {
    if angle_rad == 0.0 {
        return v;
    }
    let (sin, cos) = angle_rad.sin_cos();
    vec2(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
}

/// Where and how the map is drawn: viewport, zoom, rotation and perspective.
///
/// This is the single place that turns geography into pixels — the tiles, the
/// route overlay, the start/end dots and the arrow all go through it, so they
/// cannot drift apart (and rotating or tilting the map moves all of them
/// together).
///
/// The perspective is the classic tilted-ground mapping: after the rotation, a
/// screen offset `(u, v)` from the anchor is scaled by `D / (D - v)`. That keeps
/// the scale at the anchor exactly 1:1, stretches what is below the anchor
/// (the ground right in front of the camera) and squeezes everything ahead into
/// the horizon at `v = -D`, which is where the road visibly converges. It is a
/// pinhole projection of a ground plane, so it is invertible — which is what
/// makes panning and pointer-anchored zooming work while tilted.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub rect: Rect,
    /// World pixels of the viewport's unrotated top-left corner. Kept in `f64`:
    /// world pixels run into the millions at high zoom, where `f32` only has
    /// sub-pixel resolution left — storing this as `f32` would make the marker
    /// and the tiles wobble by about half a pixel.
    pub top_left: [f64; 2],
    pub zoom: u8,
    /// Screen rotation in radians; `0` leaves north up.
    pub rotation_rad: f32,
    /// The viewport point the map is rotated, tilted and scaled around: where
    /// `MapState.center` lands. The middle of the viewport when flat.
    pub anchor: Pos2,
    /// Distance in points from the anchor to the horizon. `0` = flat.
    pub tilt_px: f32,
    /// Magnification of the whole view around the anchor (see
    /// [`MapState::scale`]). The one place it is applied: here, on the way from
    /// geography to pixels — which is why the tiles, the route, the marker and
    /// the scale bar all stay lined up when it changes.
    pub scale: f32,
}

/// Largest compression factor the perspective may use near the horizon.
///
/// The mapping runs to infinity there, so the far field is clipped: this is what
/// keeps the drawn ground (and therefore the tile range) finite. The visual
/// horizon is where the data stops, which is why the sky is painted from the
/// same line.
const FAR_CLIP_COMPRESSION: f32 = 4.0;

/// Smallest tip that is still a tip.
///
/// The camera stands `1 / tilt` map heights above the ground, so a *smaller*
/// tilt means a higher camera: below this the view is flat to the eye anyway,
/// while the visible world depth — and with it the number of tiles to draw —
/// would keep growing without bound.
const MIN_TILT: f32 = 0.15;

/// Limits of the display magnification (`MapState::scale`).
pub const MIN_SCALE: f32 = 0.5;
pub const MAX_SCALE: f32 = 4.0;

impl View {
    pub fn new(state: &MapState, rect: Rect) -> Self {
        let (anchor, tilt_px) = if state.tilt > 0.0 {
            // `tilt` is how far the view is tipped, not how high the camera
            // stands: the ground is compressed by a camera `1 / tilt` map
            // heights up, so `tilt = 0` is flat, `tilt = 1` puts the horizon one
            // map height above the position, and a larger `tilt` brings the
            // horizon — and with it the sky above it — down into the view.
            let camera_heights = 1.0 / state.tilt.max(MIN_TILT);
            // A tilted camera cannot show the ground right below itself: the
            // mapping is only valid down to `tilt_px` below the anchor. Keep the
            // anchor far enough up that the bottom edge stays inside that range.
            let from_top = state
                .anchor_from_top
                .max(1.0 - camera_heights + 0.05)
                .clamp(0.0, 0.95);
            (
                pos2(rect.center().x, rect.min.y + from_top * rect.height()),
                camera_heights * rect.height(),
            )
        } else {
            (rect.center(), 0.0)
        };

        let (cx, cy) = latlon_to_world(state.center, state.zoom);
        Self {
            rect,
            top_left: [
                cx - (anchor.x - rect.min.x) as f64,
                cy - (anchor.y - rect.min.y) as f64,
            ],
            zoom: state.zoom,
            rotation_rad: state.rotation_rad(),
            anchor,
            tilt_px,
            scale: state.scale.clamp(MIN_SCALE, MAX_SCALE),
        }
    }

    /// The viewport point the map is rotated and tilted around.
    pub fn pivot(&self) -> Pos2 {
        self.anchor
    }

    /// Tilt a screen offset from the anchor into its flat (top-down) offset.
    fn project_tilt(&self, flat: Vec2) -> Vec2 {
        if self.tilt_px <= 0.0 {
            return flat;
        }
        let denominator = self.tilt_px - flat.y;
        if denominator <= 1e-3 {
            // Past the near singularity there is no finite answer — the ground
            // there is behind the camera, i.e. below the viewport. Push it far
            // down so a line leading there exits the screen instead of folding
            // back up towards the horizon.
            return vec2(flat.x * 1e5, 1e5);
        }
        flat * (self.tilt_px / denominator)
    }

    /// Undo the perspective: a screen offset from the anchor back to flat.
    fn unproject_tilt(&self, screen: Vec2) -> Vec2 {
        if self.tilt_px <= 0.0 {
            return screen;
        }
        // The inverse of `v → v·D/(D-v)`; clipped just below the horizon.
        let clip = self.horizon_clip();
        let y = screen.y.max(clip);
        let f = self.tilt_px / (self.tilt_px + y);
        vec2(screen.x * f, y * f)
    }

    /// The screen y (relative to the anchor) the drawn ground stops at.
    fn horizon_clip(&self) -> f32 {
        -self.tilt_px * (1.0 - 1.0 / FAR_CLIP_COMPRESSION)
    }

    /// Screen y of the horizon line itself.
    pub fn horizon_y(&self) -> f32 {
        self.anchor.y - self.tilt_px
    }

    /// Screen offset from the anchor → world-pixel offset (no translation).
    ///
    /// This is the piece that panning, pointer-anchored zooming and the visible
    /// bounds are built on, because it is the only correct answer to "how much
    /// world is under this screen distance" once the view is tilted — a screen
    /// delta is *not* a constant world delta on a tilted ground.
    pub fn offset_to_world(&self, screen_offset: Vec2) -> Vec2 {
        rotate_vec(self.unproject_tilt(screen_offset), -self.rotation_rad) / self.scale
    }

    /// Screen position of a world-pixel coordinate, including rotation and tilt.
    pub fn world_to_screen(&self, wx: f64, wy: f64) -> Pos2 {
        let flat = pos2(
            self.rect.min.x + (wx - self.top_left[0]) as f32,
            self.rect.min.y + (wy - self.top_left[1]) as f32,
        );
        let offset = rotate_vec((flat - self.anchor) * self.scale, self.rotation_rad);
        self.anchor + self.project_tilt(offset)
    }

    /// Screen position of a geographic point.
    pub fn to_screen(&self, latlon: LatLon) -> Pos2 {
        let (x, y) = latlon_to_world(latlon, self.zoom);
        self.world_to_screen(x, y)
    }

    /// A screen point back to world pixels (undoes tilt and rotation first).
    pub fn screen_to_world(&self, p: Pos2) -> (f64, f64) {
        let offset = self.offset_to_world(p - self.anchor);
        (
            self.top_left[0] + (self.anchor.x + offset.x - self.rect.min.x) as f64,
            self.top_left[1] + (self.anchor.y + offset.y - self.rect.min.y) as f64,
        )
    }

    /// Axis-aligned world-pixel bounds visible through the (rotated, tilted)
    /// viewport.
    ///
    /// A rotated viewport needs more tiles than its plain bounding box (its
    /// corners reach outside) and a tilted one needs a lot more area ahead, so
    /// this is what the tile range has to cover.
    pub fn visible_world_bounds(&self) -> (f64, f64, f64, f64) {
        let corners = [
            self.rect.left_top(),
            self.rect.right_top(),
            self.rect.right_bottom(),
            self.rect.left_bottom(),
        ];
        let mut min = (f64::INFINITY, f64::INFINITY);
        let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for corner in corners {
            let (x, y) = self.screen_to_world(corner);
            min = (min.0.min(x), min.1.min(y));
            max = (max.0.max(x), max.1.max(y));
        }
        (min.0, min.1, max.0, max.1)
    }
}

/// Draw the map and the route overlay; returns the interaction response.
///
/// `marker` is an optional geographic position to highlight, together with the
/// direction of travel there (the demo uses it for the point under the cursor in
/// the elevation profile).
///
/// `ghost` is the **best ride's** position at the same moment, drawn as a ring in the
/// route's own colour — see [`draw_ghost`] for why it is a different shape and not
/// just a different colour. It is painted *under* the live marker, so the rider's
/// own position is never hidden by the one they are chasing.
pub fn show(
    ui: &mut Ui,
    state: &mut MapState,
    tiles: &mut TileStore,
    route: Option<&Route>,
    style: &MapStyle,
    marker: Option<PositionMarker>,
    ghost: Option<LatLon>,
) -> MapResponse {
    let size = Vec2::new(
        ui.available_width().max(1.0),
        ui.available_height().max(1.0),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter_at(rect);

    let (panned, zoomed) = handle_input(ui, &response, state, style.zoom_scroll_notches);

    // Backdrop so gaps between not-yet-loaded tiles look deliberate.
    painter.rect_filled(rect, 0.0, Color32::from_gray(40));

    let view = View::new(state, rect);

    // --- sky ---------------------------------------------------------------
    // A tilted view shows the ground only up to the far clip; above it there is
    // nothing to draw, so paint it as sky and let the data edge read as the
    // horizon.
    let mut ground = painter.clone();
    if view.tilt_px > 0.0 {
        let sky_bottom = (view.anchor.y + view.horizon_clip()).clamp(rect.min.y, rect.max.y);
        if sky_bottom > rect.min.y {
            painter.rect_filled(
                Rect::from_min_max(rect.min, pos2(rect.max.x, sky_bottom)),
                0.0,
                SKY_COLOR,
            );
        }
        // Everything on the ground is clipped at the horizon: beyond it there is
        // no ground to paint, so tiles, route line and dots have to stop there
        // instead of stacking up in the sky.
        ground.set_clip_rect(Rect::from_min_max(pos2(rect.min.x, sky_bottom), rect.max));
    }

    // --- tiles -------------------------------------------------------------
    let tiles_visible = draw_tiles(&ground, &view, tiles);

    // --- route overlay -----------------------------------------------------
    if let Some(route) = route {
        draw_route(&ground, &view, route, style);
    }

    // --- the best ride's position, then the rider's own ---------------------
    // Ghost first and arrow after, so the arrow is never behind the thing it is
    // being compared with.
    if let Some(ghost) = ghost {
        draw_ghost(&painter, &view, ghost, route_color(style));
    }
    if let Some(marker) = marker {
        draw_heading_arrow(&painter, &view, marker);
    }

    // --- attribution -------------------------------------------------------
    if style.attribution {
        draw_attribution(&painter, rect, &style.attribution_text);
    }

    MapResponse {
        hovered: response.hovered(),
        response,
        tiles_visible,
        panned,
        zoomed,
    }
}

/// Draw every tile the rotated viewport can see; returns how many were in view.
fn draw_tiles(painter: &egui::Painter, view: &View, tiles: &mut TileStore) -> usize {
    // The rotated viewport reaches outside its plain bounding box, so the tile
    // range is taken from the bounding box of the *rotated* corners.
    let (min_x, min_y, max_x, max_y) = view.visible_world_bounds();
    let (x0, y0, x1, y1) = tile_range(min_x, min_y, max_x - min_x, max_y - min_y, view.zoom);
    let mut visible = 0usize;
    for ty in y0..=y1 {
        for tx in x0..=x1 {
            visible += 1;
            let id = TileId::new(view.zoom, tx, ty);
            let (left, top) = (tx as f64 * TILE_SIZE, ty as f64 * TILE_SIZE);
            match tiles.texture(id) {
                Some(tex) => draw_textured_tile(painter, view, tex.id(), left, top),
                None => {
                    // The placeholder is a flat fill: nothing to sample, so four
                    // corners still describe it exactly.
                    let corners = [
                        view.world_to_screen(left, top),
                        view.world_to_screen(left + TILE_SIZE, top),
                        view.world_to_screen(left + TILE_SIZE, top + TILE_SIZE),
                        view.world_to_screen(left, top + TILE_SIZE),
                    ];
                    painter.add(Shape::convex_polygon(
                        corners.to_vec(),
                        Color32::from_gray(55),
                        Stroke::NONE,
                    ));
                }
            }
        }
    }
    visible
}

/// How many cells a tile is split into per axis when the view is tilted.
///
/// `painter.image` can only place axis-aligned rectangles, so a rotated map has
/// to go through a mesh — and a tilted one needs it even more: its quads are
/// trapezia. But a mesh alone is not enough. `epaint` interpolates a mesh's
/// texture coordinates **affinely in screen space** — there is no perspective
/// divide — while a tilted tile has to be sampled with the very `D / (D - v)`
/// factor its *geometry* uses. Drawing a whole 256 px tile from its four corners
/// therefore paints the map's **content** shifted against everything projected
/// exactly, such as the route line, and the shift is largest in the middle of a
/// tile: the track drifts off the road it belongs to.
///
/// Splitting the tile into an `n × n` grid of exactly projected cells shrinks
/// that error like `1 / n²` — at 8 it is a fraction of a pixel — for a handful of
/// extra vertices per tile.
pub const TILE_SUBDIVISIONS: usize = 8;

/// Draw a tile as a texture-mapped mesh, subdivided so the perspective is
/// sampled correctly (see [`TILE_SUBDIVISIONS`]).
fn draw_textured_tile(
    painter: &egui::Painter,
    view: &View,
    texture: egui::TextureId,
    left: f64,
    top: f64,
) {
    // Untilted the mapping is affine and one quad is already exact.
    let n = if view.tilt_px > 0.0 {
        TILE_SUBDIVISIONS
    } else {
        1
    };
    let stride = n + 1;
    let mut mesh = egui::Mesh::with_texture(texture);
    for iy in 0..=n {
        for ix in 0..=n {
            let (fx, fy) = (ix as f64 / n as f64, iy as f64 / n as f64);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: view.world_to_screen(left + fx * TILE_SIZE, top + fy * TILE_SIZE),
                uv: pos2(fx as f32, fy as f32),
                color: Color32::WHITE,
            });
        }
    }
    for iy in 0..n as u32 {
        for ix in 0..n as u32 {
            let a = iy * stride as u32 + ix;
            let (b, c, d) = (a + 1, a + stride as u32, a + stride as u32 + 1);
            mesh.indices.extend([a, b, d, a, d, c]);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// Pan and zoom. Returns `(panned, zoomed)` for this frame — the app leaves the
/// navigation view on a pan, but keeps it (and adopts the new zoom as its own)
/// on a zoom.
fn handle_input(
    ui: &Ui,
    response: &Response,
    state: &mut MapState,
    notches_per_step: f32,
) -> (bool, bool) {
    let mut panned = false;
    let mut zoomed = false;

    // Drag to pan: the ground under the pointer must stay under it, which on a
    // turned or tilted map is not a constant world shift (see `pan_centre`).
    if response.dragged()
        && let Some(pointer) = response.interact_pointer_pos()
    {
        let view = View::new(state, response.rect);
        state.center = pan_centre(
            state.center,
            &view,
            pointer - view.anchor,
            response.drag_delta(),
        );
        panned = true;
    }

    // Wheel to zoom. Use the discrete MouseWheel events, NOT
    // `smooth_scroll_delta`: that one is smoothed and decays over several
    // frames, so testing it once per frame fires the zoom repeatedly for a
    // single notch (the "wheel zooms way too far" bug).
    if response.hovered() {
        let (notches, pointer) = ui.input(|i| {
            let mut acc = 0.0f32;
            for event in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = event {
                    acc += wheel_notches(*unit, delta.y);
                }
            }
            (acc, i.pointer.hover_pos())
        });
        if notches != 0.0 {
            state.wheel_accum += notches;
            let steps = wheel_zoom_steps(&mut state.wheel_accum, notches_per_step);
            if steps != 0 {
                let before = state.zoom;
                apply_zoom_steps(state, response.rect, pointer, steps);
                // At the zoom limit nothing changed, and that is not a zoom.
                zoomed = state.zoom != before;
            }
        }
    }

    (panned, zoomed)
}

/// Convert one wheel event into "notches" so a line-based mouse wheel
/// (`unit = Line`, the usual ±1 per notch) and a point-based trackpad report
/// comparable magnitudes.
pub fn wheel_notches(unit: egui::MouseWheelUnit, delta_y: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Point => delta_y / POINTS_PER_NOTCH,
        egui::MouseWheelUnit::Line => delta_y,
        egui::MouseWheelUnit::Page => delta_y * POINTS_PER_NOTCH,
    }
}

/// Consume accumulated wheel notches and return the number of zoom steps to
/// apply. The remainder stays in `accum`, so slow scrolling accumulates instead
/// of being lost, and the result is clamped so a fast fling cannot jump the
/// whole way through the zoom range at once.
pub fn wheel_zoom_steps(accum: &mut f32, notches_per_step: f32) -> i32 {
    let threshold = if notches_per_step > 0.0 {
        notches_per_step
    } else {
        1.0
    };
    let raw = (*accum / threshold).trunc();
    let steps = raw.clamp(-MAX_STEPS_PER_FRAME as f32, MAX_STEPS_PER_FRAME as f32) as i32;
    if steps != 0 {
        // Only subtract what was actually applied; keep the rest for later.
        *accum -= steps as f32 * threshold;
    }
    // Never let the residue grow without bound.
    *accum = accum.clamp(-4.0 * threshold, 4.0 * threshold);
    steps
}

/// Change the zoom by `steps` levels, keeping the geographic point under the
/// pointer fixed (pointer-anchored zoom).
fn apply_zoom_steps(state: &mut MapState, rect: Rect, pointer: Option<Pos2>, steps: i32) {
    let new_zoom = (state.zoom as i32 + steps).clamp(state.min_zoom as i32, state.max_zoom as i32);
    let new_zoom = new_zoom as u8;
    if new_zoom == state.zoom {
        return;
    }
    let old = state.zoom;
    let old_view = View::new(state, rect);
    let anchor_ll = pointer.filter(|p| rect.contains(*p)).map(|p| {
        // `screen_to_world` undoes the rotation and the tilt, so the point under
        // the cursor stays put even on a turned, tilted map.
        let (wx, wy) = old_view.screen_to_world(p);
        world_to_latlon(wx, wy, old)
    });
    state.zoom = new_zoom;
    if let (Some(anchor_ll), Some(p)) = (anchor_ll, pointer) {
        // Where that geographic point is in world pixels at the new zoom.
        let (ax, ay) = latlon_to_world(anchor_ll, new_zoom);
        // The world offset it has to keep: the one it has on screen right now.
        // Rotation, tilt and anchor do not change with the zoom, so the old
        // view's answer is still the right one.
        let offset = old_view.offset_to_world(p - old_view.anchor);
        state.center = world_to_latlon(ax - offset.x as f64, ay - offset.y as f64, new_zoom);
    }
}

/// The colour the route line is drawn in — and the best ride's ring with it, so the
/// two cannot drift apart when `[map] route_color` changes.
pub(crate) fn route_color(style: &MapStyle) -> Color32 {
    Color32::from_rgb(
        style.route_color[0],
        style.route_color[1],
        style.route_color[2],
    )
}

fn draw_route(painter: &egui::Painter, view: &View, route: &Route, style: &MapStyle) {
    let color = route_color(style);
    for seg in &route.segments {
        if seg.len() < 2 {
            continue;
        }
        let pts: Vec<Pos2> = seg.iter().map(|p| view.to_screen(p.latlon)).collect();
        if style.route_casing {
            painter.add(Shape::line(
                pts.clone(),
                Stroke::new(style.route_width + 2.5, Color32::from_white_alpha(200)),
            ));
        }
        painter.add(Shape::line(pts, Stroke::new(style.route_width, color)));
    }

    // Start/end markers on the first and last point overall.
    if let (Some(first), Some(last)) = (route.points().next(), route.points().last()) {
        for (p, c) in [(first, Color32::from_rgb(40, 160, 70)), (last, color)] {
            let pos = view.to_screen(p.latlon);
            painter.circle_filled(pos, 5.0, Color32::from_white_alpha(220));
            painter.circle_filled(pos, 3.0, c);
        }
    }
}

/// The heading arrow: where the track is, and which way it runs.
///
/// Vertices are emitted in the order **tip, back-left, back-right**, so the
/// anchor of the position is the midpoint of the two base corners. The white
/// outline keeps it readable on dark and light tiles; the tip carries the
/// direction of travel.
///
/// With a north-up map the arrow points the real compass way (`heading`); with
/// `bearing_up == heading` the map is turned so the tip points straight up,
/// which is what makes it a navigation display.
fn draw_heading_arrow(painter: &egui::Painter, view: &View, marker: PositionMarker) {
    let anchor = view.to_screen(marker.latlon);
    if !view.rect.expand(32.0).contains(anchor) {
        return; // panned away — nothing to paint
    }

    let Some(heading) = marker.heading_deg else {
        // No direction known (a single-point track): stay a plain ring so the
        // position is still visible.
        painter.circle_filled(anchor, 8.0, Color32::from_white_alpha(215));
        painter.circle_filled(anchor, 6.0, MARKER_COLOR);
        painter.circle_filled(anchor, 2.0, Color32::WHITE);
        return;
    };

    // Compass heading as a screen direction (north-up frame), then turned with
    // the map so the arrow stays glued to the track.
    let theta = (heading as f32).to_radians();
    let forward = rotate_vec(vec2(theta.sin(), -theta.cos()), view.rotation_rad);
    let side = vec2(-forward.y, forward.x);

    let tip = anchor + forward * ARROW_LENGTH;
    let back_left = anchor - forward * ARROW_BACK + side * ARROW_HALF_WIDTH;
    let back_right = anchor - forward * ARROW_BACK - side * ARROW_HALF_WIDTH;
    painter.add(Shape::convex_polygon(
        vec![tip, back_left, back_right],
        MARKER_COLOR,
        Stroke::new(2.0, Color32::WHITE),
    ));
    painter.circle_filled(anchor, 2.0, Color32::WHITE);
}

/// The best ride's position: a **ring**, in the route's own colour.
///
/// A second arrow was the obvious choice and the wrong one: the arrow is *you*
/// (it points where you are going, and it is the one mark on the map that moves
/// with your legs). The best ride is a position and nothing else — no heading
/// worth drawing, since it is where it *was*, not where it is going — so it gets a
/// shape of its own. Two rings, one red one blue, would still be told apart from
/// the saddle; two arrows would not.
///
/// The colour is the route's (`route_color`), so the ring says "this is on the best
/// ride's line" and follows `[map] route_color` with it; the white casing is the
/// arrow's, and is what keeps the ring a ring where it sits on that line.
fn draw_ghost(painter: &egui::Painter, view: &View, at: LatLon, color: Color32) {
    let anchor = view.to_screen(at);
    if !view.rect.expand(32.0).contains(anchor) {
        return; // panned away — nothing to paint
    }
    painter.circle_stroke(
        anchor,
        GHOST_RADIUS,
        Stroke::new(GHOST_CASING * 2.0, Color32::from_white_alpha(215)),
    );
    painter.circle_stroke(anchor, GHOST_RADIUS, Stroke::new(GHOST_CASING, color));
}

fn draw_attribution(painter: &egui::Painter, rect: Rect, text: &str) {
    let font = FontId::proportional(11.0);
    let galley = painter.layout_no_wrap(text.to_string(), font, Color32::from_gray(230));
    let pos = pos2(
        rect.max.x - galley.size().x - 8.0,
        rect.max.y - galley.size().y - 6.0,
    );
    painter.rect_filled(
        Rect::from_min_size(pos, galley.size()).expand(3.0),
        2.0,
        Color32::from_black_alpha(140),
    );
    painter.galley(pos, galley, Color32::from_gray(230));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_bounds_centres_and_zooms_in() {
        let mut state = MapState::new(LatLon::new(0.0, 0.0), 12, 2, 19);
        let bounds = Bounds {
            min_lat: 48.10,
            max_lat: 48.20,
            min_lon: 11.50,
            max_lon: 11.70,
        };
        state.fit_bounds(bounds, vec2(900.0, 700.0), 40.0);
        assert_eq!(state.center, bounds.center());
        // A 0.2°x0.1° box at zoom 12 spans ~583x437 world pixels and fits the
        // 820x620 available area; zoom 13 (1165x873) would not. Verified with
        // an independent calculation, so this pins the level, not just a bound.
        assert_eq!(state.zoom, 12, "zoom = {}", state.zoom);
    }

    #[test]
    fn fit_bounds_respects_min_zoom_for_huge_bounds() {
        let mut state = MapState::new(LatLon::new(0.0, 0.0), 12, 2, 19);
        let world = Bounds {
            min_lat: -80.0,
            max_lat: 80.0,
            min_lon: -179.0,
            max_lon: 179.0,
        };
        state.fit_bounds(world, vec2(400.0, 300.0), 20.0);
        assert_eq!(state.zoom, 2);
    }

    // --- wheel zoom sensitivity -------------------------------------------
    // Regression: a single wheel notch used to change the zoom several levels,
    // because the code tested the smoothed, multi-frame `smooth_scroll_delta`
    // once per frame. Zoom now works on discrete notches with a threshold.

    #[test]
    fn one_notch_gives_exactly_one_zoom_step() {
        let mut accum = 0.0;
        // A typical mouse wheel notch reports one line.
        accum += wheel_notches(egui::MouseWheelUnit::Line, 1.0);
        assert_eq!(wheel_zoom_steps(&mut accum, 1.0), 1);
        // The notch was fully consumed, so no second step on the next frame.
        assert_eq!(wheel_zoom_steps(&mut accum, 1.0), 0);
        assert!(accum.abs() < 1e-6, "accum = {accum}");
    }

    #[test]
    fn a_partial_notch_does_not_zoom_but_accumulates() {
        let mut accum = 0.0;
        // Trackpad-style point deltas of 20 points are 0.4 notches: not enough.
        accum += wheel_notches(egui::MouseWheelUnit::Point, 20.0);
        assert_eq!(wheel_zoom_steps(&mut accum, 1.0), 0);
        assert!((accum - 0.4).abs() < 1e-6, "accum = {accum}");
        // Three more such events reach 1.6 -> one step, 0.6 kept.
        for _ in 0..3 {
            accum += wheel_notches(egui::MouseWheelUnit::Point, 20.0);
        }
        assert_eq!(wheel_zoom_steps(&mut accum, 1.0), 1);
        assert!((accum - 0.6).abs() < 1e-6, "accum = {accum}");
    }

    #[test]
    fn negative_notches_zoom_out() {
        let mut accum = wheel_notches(egui::MouseWheelUnit::Line, -2.0);
        assert_eq!(wheel_zoom_steps(&mut accum, 1.0), -2);
        assert!(accum.abs() < 1e-6);
    }

    #[test]
    fn a_fast_fling_is_capped_per_frame() {
        let mut accum = wheel_notches(egui::MouseWheelUnit::Page, 100.0);
        // Far more notches than allowed: the step count is clamped.
        assert_eq!(wheel_zoom_steps(&mut accum, 1.0), MAX_STEPS_PER_FRAME);
    }

    #[test]
    fn a_double_threshold_halves_the_speed() {
        let mut accum = 0.0;
        accum += wheel_notches(egui::MouseWheelUnit::Line, 1.0);
        assert_eq!(wheel_zoom_steps(&mut accum, 2.0), 0, "first notch is kept");
        accum += wheel_notches(egui::MouseWheelUnit::Line, 1.0);
        // Two notches are in: exactly one step, nothing left over.
        assert_eq!(
            wheel_zoom_steps(&mut accum, 2.0),
            1,
            "two notches = one step"
        );
        assert!(accum.abs() < 1e-6, "accum = {accum}");
    }

    #[test]
    fn zero_threshold_does_not_divide_by_zero() {
        // A broken config must not produce a division by zero / panic.
        let mut accum = 1.0;
        assert_eq!(wheel_zoom_steps(&mut accum, 0.0), 1);
    }

    // --- projection / marker placement --------------------------------------

    #[test]
    fn the_map_centre_lands_on_the_centre_of_the_viewport() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 600.0));
        let state = MapState::new(LatLon::new(48.1374, 11.5755), 12, 2, 19);
        let view = View::new(&state, rect);
        let p = view.to_screen(state.center);
        assert!(
            (p.x - rect.center().x).abs() < 0.5 && (p.y - rect.center().y).abs() < 0.5,
            "centre projected to {p:?}, viewport centre is {:?}",
            rect.center()
        );
    }

    #[test]
    fn north_is_up_east_is_right_and_the_scale_matches_the_projection() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let state = MapState::new(LatLon::new(48.1374, 11.5755), 12, 2, 19);
        let view = View::new(&state, rect);
        let delta = 0.01;
        let p = view.to_screen(LatLon::new(48.1374 + delta, 11.5755 + delta));
        let centre = rect.center();
        assert!(p.x > centre.x, "east must be to the right");
        assert!(p.y < centre.y, "north must be up");

        // Independently checkable: at zoom 12 the world is 256*2^12 pixels for
        // 360°, so one pixel is 360/2^20 = 3.4332e-4 degrees of longitude and
        // 0.01° of longitude is 29.13 px. Latitude is stretched by 1/cos(lat),
        // which at 48.1374° gives 29.13/0.66754 = 43.63 px.
        assert!(
            (p.x - centre.x - 29.13).abs() < 0.2,
            "longitude offset = {} px",
            p.x - centre.x
        );
        assert!(
            (centre.y - p.y - 43.63).abs() < 0.5,
            "latitude offset = {} px",
            centre.y - p.y
        );
    }

    // --- rotation (navigation view) ------------------------------------------

    #[test]
    fn rotating_the_map_puts_the_given_bearing_at_the_top() {
        // Same setup as the north-up test above, but with "east is up". The
        // point that was to the right must move above the centre, and the point
        // that was above the centre must move to the left — a 90° turn of the
        // whole map, not a re-centring.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 12, 2, 19);
        state.bearing_up = 90.0;
        let view = View::new(&state, rect);
        let centre = rect.center();

        let east = view.to_screen(LatLon::new(48.1374, 11.5855));
        assert!(
            east.y < centre.y - 20.0 && (east.x - centre.x).abs() < 0.5,
            "east should sit above the centre, got {east:?} vs {centre:?}"
        );

        let north = view.to_screen(LatLon::new(48.1474, 11.5755));
        assert!(
            north.x < centre.x - 20.0 && (north.y - centre.y).abs() < 0.5,
            "north should sit left of the centre, got {north:?} vs {centre:?}"
        );
    }

    #[test]
    fn rotation_keeps_distances_and_round_trips() {
        let rect = Rect::from_min_size(pos2(5.0, 7.0), vec2(640.0, 480.0));
        let mut state = MapState::new(LatLon::new(48.1, 11.5), 13, 2, 19);
        state.bearing_up = 37.0;
        let view = View::new(&state, rect);

        let ll = LatLon::new(48.105, 11.51);
        let on_screen = view.to_screen(ll);
        let (wx, wy) = view.screen_to_world(on_screen);
        let back = world_to_latlon(wx, wy, state.zoom);
        assert!(
            (back.lat - ll.lat).abs() < 1e-6 && (back.lon - ll.lon).abs() < 1e-6,
            "screen → world must round-trip, got {back:?} for {ll:?}"
        );

        // Rotation about the centre: the distance from the pivot is unchanged.
        let centre = rect.center();
        let before = View::new(
            &MapState {
                bearing_up: 0.0,
                ..state
            },
            rect,
        )
        .to_screen(ll);
        let d0 = (before - centre).length();
        let d1 = (on_screen - centre).length();
        assert!(
            (d0 - d1).abs() < 0.01,
            "rotation must not scale: {d0} vs {d1}"
        );
    }

    #[test]
    fn dragging_a_rotated_map_keeps_the_point_under_the_pointer() {
        // Panning must follow the pointer even when the map is turned: the
        // geographic point that was under the drag target has to end up under it
        // again after the drag. Checked through the projection (verified above),
        // not by re-deriving the pan formula.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 14, 2, 19);
        state.bearing_up = 30.0;

        let view_before = View::new(&state, rect);
        let grab_at = rect.center() + vec2(120.0, -80.0);
        let (wx, wy) = view_before.screen_to_world(grab_at);
        let grabbed = world_to_latlon(wx, wy, state.zoom);

        let delta = vec2(35.0, -18.0);
        let after = MapState {
            center: pan_centre(
                state.center,
                &view_before,
                grab_at - view_before.anchor,
                delta,
            ),
            ..state
        };
        let view_after = View::new(&after, rect);
        let now = view_after.to_screen(grabbed);
        let expected = grab_at + delta;
        assert!(
            (now - expected).length() < 0.5,
            "after the drag the grabbed point is at {now:?}, expected {expected:?}"
        );
    }

    #[test]
    fn dragging_a_tilted_map_keeps_the_point_under_the_pointer() {
        // Same claim with the perspective on. A screen delta is NOT a constant
        // world delta on tilted ground, so this is the test that catches a pan
        // that ignores the tilt (the map would slide at the wrong speed, and by
        // wildly different amounts at the top and the bottom of the screen).
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 16, 2, 19);
        state.bearing_up = 20.0;
        state.tilt = 2.0; // camera half a map height above the ground
        state.anchor_from_top = 0.75;

        let view_before = View::new(&state, rect);
        // Deliberately grab *up* the screen, where the compression is strong.
        let grab_at = pos2(rect.center().x + 60.0, view_before.anchor.y - 150.0);
        let (wx, wy) = view_before.screen_to_world(grab_at);
        let grabbed = world_to_latlon(wx, wy, state.zoom);

        let delta = vec2(40.0, -25.0);
        let after = MapState {
            center: pan_centre(
                state.center,
                &view_before,
                grab_at - view_before.anchor,
                delta,
            ),
            ..state
        };
        let now = View::new(&after, rect).to_screen(grabbed);
        let expected = grab_at + delta;
        assert!(
            (now - expected).length() < 0.5,
            "after the drag the grabbed point is at {now:?}, expected {expected:?}"
        );
    }

    #[test]
    fn a_north_up_drag_moves_the_centre_straight_the_other_way() {
        // The unrotated, flat case, checkable by hand: dragging 100 px to the
        // right moves the centre 100 px west, i.e. the same latitude and a lower
        // longitude, by the pixel scale of the zoom level.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let centre = LatLon::new(48.0, 11.0);
        let state = MapState::new(centre, 12, 2, 19);
        let view = View::new(&state, rect);
        let after = pan_centre(centre, &view, vec2(100.0, 40.0), vec2(100.0, 0.0));
        assert!(
            (after.lat - centre.lat).abs() < 1e-9,
            "latitude must not move"
        );
        // 100 world px at zoom 12: 100 * 360 / 2^20 degrees.
        let expected = centre.lon - 100.0 * 360.0 / (256.0 * 4096.0);
        assert!(
            (after.lon - expected).abs() < 1e-9,
            "longitude moved to {}, expected {expected}",
            after.lon
        );
    }

    #[test]
    fn a_rotated_drag_is_not_the_same_as_an_unrotated_one() {
        // Guard against the rotation being dropped: at 90° the given screen drag
        // has to move the map along a different axis than it does at 0°.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let centre = LatLon::new(48.0, 11.0);
        let mut state = MapState::new(centre, 14, 2, 19);
        let plain = pan_centre(
            centre,
            &View::new(&state, rect),
            Vec2::ZERO,
            vec2(100.0, 0.0),
        );
        state.bearing_up = 90.0;
        let turned = pan_centre(
            centre,
            &View::new(&state, rect),
            Vec2::ZERO,
            vec2(100.0, 0.0),
        );
        assert!((plain.lat - centre.lat).abs() < 1e-9);
        assert!((turned.lon - centre.lon).abs() < 1e-9);
        assert!(
            (turned.lat - centre.lat).abs() > 1e-4,
            "at 90° the same drag must move the map north/south, got {turned:?}"
        );
    }

    // --- perspective (tilted view) ------------------------------------------

    #[test]
    fn a_smaller_tilt_is_a_flatter_view() {
        // The tilt number has to mean what its name says: smaller = less leaned.
        // The lean shows up as how far up the horizon sits — a flatter view
        // pushes it out of the top of the map, a stronger one brings it down.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 700.0));
        let horizon_of = |tilt: f32| {
            let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 18, 2, 19);
            state.anchor_from_top = 0.75; // the app's navigation view
            state.tilt = tilt;
            View::new(&state, rect).horizon_y()
        };

        let leaned = horizon_of(2.0);
        let flatter = horizon_of(1.5);
        let flat = horizon_of(0.2);

        assert!(
            flatter < leaned,
            "1.5 must be flatter than 2.0, so its horizon sits higher: {flatter} vs {leaned}"
        );
        assert!(
            flatter > rect.min.y && flatter < 0.2 * rect.height(),
            "1.5 is the navigation look: a thin strip of sky, got {flatter}"
        );
        assert!(
            flat < rect.min.y,
            "a very small tilt puts the camera so high that the horizon leaves \
             the view entirely (flat to the eye), got {flat}"
        );
        // ... and the flattest view still leaves the ground under the position.
        for tilt in [0.2f32, 1.5, 2.0] {
            let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 18, 2, 19);
            state.anchor_from_top = 0.75;
            state.tilt = tilt;
            let view = View::new(&state, rect);
            let (wx, wy) = view.screen_to_world(view.anchor);
            assert!(
                wx.is_finite() && wy.is_finite(),
                "the ground under the anchor must stay valid at tilt {tilt}"
            );
        }
    }

    #[test]
    fn the_flat_view_is_untouched_by_the_tilt_code() {
        // tilt == 0 must be exactly the old top-down projection: the map centre
        // in the middle, 1:1 scale, no horizon.
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(800.0, 600.0));
        let state = MapState::new(LatLon::new(48.1374, 11.5755), 12, 2, 19);
        let view = View::new(&state, rect);
        assert_eq!(view.tilt_px, 0.0);
        assert_eq!(view.anchor, rect.center());
        let centre = view.to_screen(state.center);
        assert!(
            (centre - rect.center()).length() < 0.5,
            "flat view must keep the centre in the middle, got {centre:?}"
        );
    }

    #[test]
    fn the_tilt_keeps_the_scale_at_the_anchor_and_converges_on_the_horizon() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 16, 2, 19);
        state.tilt = 2.0; // camera half a map height above the ground
        state.anchor_from_top = 0.75;
        let view = View::new(&state, rect);

        // The anchor is where the map centre lands, and it is low on the screen.
        let centre = view.to_screen(state.center);
        assert!(
            (centre - view.anchor).length() < 0.5,
            "the map centre must sit on the anchor, got {centre:?} vs {:?}",
            view.anchor
        );
        assert!(
            (view.anchor.y - rect.min.y) / rect.height() > 0.6,
            "a tilted navigation view keeps the position in the lower part"
        );

        // 1:1 at the anchor, to first order: the scale there is the flat map's.
        // Measured as a difference of two projected points, so the sub-pixel
        // rounding of the projection cancels out.
        let (wx, wy) = latlon_to_world(state.center, state.zoom);
        let h = 5.0_f64;
        let step =
            (view.world_to_screen(wx, wy - h) - view.world_to_screen(wx, wy + h)).length() as f64;
        let scale = step / (2.0 * h);
        assert!(
            (scale - 1.0).abs() < 0.02,
            "the scale at the anchor must stay 1:1, got {scale}"
        );

        // Everything ahead converges on the horizon and never passes it.
        let mut previous = f32::INFINITY;
        for metres in [50.0_f64, 200.0, 1000.0, 10_000.0] {
            let y = view.world_to_screen(wx, wy - metres / 0.6).y;
            assert!(
                y <= previous + 0.01,
                "points further ahead must not move back down ({metres} m)"
            );
            assert!(
                y > view.horizon_y(),
                "nothing may be drawn above the horizon"
            );
            previous = y;
        }
        // The far field stops just below the horizon, which is what keeps the
        // tile range finite.
        assert!(previous > view.horizon_y() + 1.0);
    }

    #[test]
    fn the_tilt_round_trips_and_clips_the_far_field() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 15, 2, 19);
        state.tilt = 2.0; // camera half a map height above the ground
        state.anchor_from_top = 0.75;
        state.bearing_up = 42.0;
        let view = View::new(&state, rect);

        // Round trip for points on the drawn ground.
        for offset in [vec2(10.0, 10.0), vec2(-60.0, 80.0), vec2(120.0, -100.0)] {
            let p = view.anchor + offset;
            let (wx, wy) = view.screen_to_world(p);
            let back = view.world_to_screen(wx, wy);
            assert!(
                (back - p).length() < 0.05,
                "screen → world → screen drifted for {offset:?}: {p:?} vs {back:?}"
            );
        }

        // A screen offset that would be beyond the horizon is clipped instead of
        // exploding, so the visible bounds stay usable.
        let far = view.offset_to_world(vec2(0.0, -10_000.0)).length();
        let near = view.offset_to_world(vec2(0.0, -100.0)).length();
        assert!(
            far < near * 40.0,
            "the far clip should bound the draw distance, got {far} vs {near}"
        );
    }

    #[test]
    fn a_tilted_view_sees_further_ahead_than_behind() {
        // The point of tilting: much more ground in front of the position than
        // behind it, at the same screen height.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 16, 2, 19);
        state.tilt = 2.0; // camera half a map height above the ground
        state.anchor_from_top = 0.75;
        let view = View::new(&state, rect);

        let ahead = view
            .offset_to_world(vec2(0.0, -0.4 * rect.height()))
            .y
            .abs();
        let behind = view
            .offset_to_world(vec2(0.0, 0.25 * rect.height()))
            .y
            .abs();
        assert!(
            ahead > behind * 2.0,
            "a tilted view must look further ahead ({ahead}) than behind ({behind})"
        );
    }

    #[test]
    fn a_gentle_lean_at_the_top_zoom_stays_cheap() {
        // The settings the app ships with: maximum zoom and a gentle lean. With
        // the horizon far above the top of the map there is no sky on screen and
        // the cost is about twice the flat view's tiles, not hundreds — this is
        // the guard against "more lean is free".
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 700.0));
        let view_of = |tilt: f32| {
            let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 19, 2, 19);
            state.tilt = tilt;
            state.anchor_from_top = 0.75;
            View::new(&state, rect)
        };
        let slots = |view: &View, zoom: u8| -> u64 {
            let (min_x, min_y, max_x, max_y) = view.visible_world_bounds();
            let (x0, y0, x1, y1) = tile_range(min_x, min_y, max_x - min_x, max_y - min_y, zoom);
            (x1 - x0 + 1) as u64 * (y1 - y0 + 1) as u64
        };

        let flat = slots(&view_of(0.0), 19);
        let gentle = slots(&view_of(0.5), 19);
        assert!(
            gentle < 3 * flat,
            "a gentle lean must stay near the flat cost: {gentle} vs {flat} slots"
        );
        assert!(gentle <= 64, "and bounded, got {gentle} slots");

        // `tilt = 0.5` puts the horizon well above the map: no sky, the ground
        // fills the view (the sky only appears from roughly tilt > 1.1).
        assert!(
            view_of(0.5).horizon_y() < rect.min.y,
            "the horizon must be off the top of the map"
        );
        assert!(
            view_of(1.5).horizon_y() > rect.min.y,
            "a stronger lean brings the horizon — and the sky — into the view"
        );
    }

    #[test]
    fn a_tilted_view_keeps_the_tile_range_bounded() {
        // The perspective runs to infinity at the horizon. If the far field were
        // not clipped, the visible bounds — and with them the tile requests —
        // would explode; this is the guard for that.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 700.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 18, 2, 19);
        state.tilt = 2.0; // camera half a map height above the ground
        state.anchor_from_top = 0.75;
        let view = View::new(&state, rect);

        let (min_x, min_y, max_x, max_y) = view.visible_world_bounds();
        let (x0, y0, x1, y1) = tile_range(min_x, min_y, max_x - min_x, max_y - min_y, state.zoom);
        let count = (x1 - x0 + 1) as u64 * (y1 - y0 + 1) as u64;
        assert!(
            count < 400,
            "a tilted view must not ask for the whole world: {count} tiles"
        );
        assert!(count > 12, "but it does need the ground, got {count} tiles");
    }

    #[test]
    fn the_anchor_is_kept_inside_the_valid_range() {
        // A tilted camera cannot show the ground right under itself: if the
        // anchor were too low, the bottom of the screen would be past the
        // singularity and the near field would flip. The guard must push it up.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let mut state = MapState::new(LatLon::new(48.1374, 11.5755), 16, 2, 19);
        state.tilt = 2.0; // camera half a map height above the ground
        state.anchor_from_top = 0.4; // nonsense: below the guard
        let view = View::new(&state, rect);

        let bottom = view.offset_to_world(vec2(0.0, rect.max.y - view.anchor.y));
        assert!(
            bottom.y > 0.0 && bottom.y < view.tilt_px * 4.0,
            "the bottom edge must stay on the near side of the singularity, got {bottom:?}"
        );
        // Every viewport corner still maps to a finite place.
        for corner in [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ] {
            let (x, y) = view.screen_to_world(corner);
            assert!(
                x.is_finite() && y.is_finite(),
                "corner {corner:?} did not project"
            );
        }
    }

    #[test]
    fn a_rotated_view_needs_more_tiles_than_its_bounding_box() {
        // A square viewport turned by 45° reaches sqrt(2) further into the world
        // in each axis; if the tile range ignored that, the corners would stay
        // empty while panning.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(512.0, 512.0));
        let mut state = MapState::new(LatLon::new(48.0, 11.0), 12, 2, 19);
        let straight = View::new(&state, rect).visible_world_bounds();
        state.bearing_up = 45.0;
        let turned = View::new(&state, rect).visible_world_bounds();

        let size_straight = (straight.2 - straight.0, straight.3 - straight.1);
        let size_turned = (turned.2 - turned.0, turned.3 - turned.1);
        assert!(
            (size_straight.0 - 512.0).abs() < 0.01 && (size_straight.1 - 512.0).abs() < 0.01,
            "north-up bounds should be the viewport itself, got {size_straight:?}"
        );
        let expected = 512.0 * std::f64::consts::SQRT_2;
        assert!(
            (size_turned.0 - expected).abs() < 0.5 && (size_turned.1 - expected).abs() < 0.5,
            "45° bounds should be {expected:.0} px, got {size_turned:?}"
        );
    }

    #[test]
    fn magnification_scales_the_whole_view_around_the_anchor() {
        // What `scale` is for: everything gets bigger together, reading better
        // from further away, while the zoom — and with it which tiles are drawn
        // and what the map shows — stays exactly as it was.
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let centre = LatLon::new(48.0, 11.0);
        let plain = MapState::new(centre, 13, 2, 19);
        let magnified = MapState {
            scale: 2.0,
            ..plain
        };

        let plain_view = View::new(&plain, rect);
        let magnified_view = View::new(&magnified, rect);

        // The centre does not move: the magnification happens about the anchor.
        assert!((plain_view.to_screen(centre) - magnified_view.to_screen(centre)).length() < 0.01);
        assert_eq!(magnified_view.zoom, plain_view.zoom);

        // A point 100 world pixels out is twice as far from the anchor.
        let (cx, cy) = latlon_to_world(centre, 13);
        let near = (plain_view.world_to_screen(cx + 100.0, cy) - plain_view.anchor).length();
        let far = (magnified_view.world_to_screen(cx + 100.0, cy) - magnified_view.anchor).length();
        assert!((near - 100.0).abs() < 0.01, "1:1 gave {near}");
        assert!((far - 200.0).abs() < 0.01, "2x gave {far}");

        // Screen back to world must stay the exact inverse, or panning drifts.
        let screen = magnified_view.world_to_screen(cx + 100.0, cy + 60.0);
        let (wx, wy) = magnified_view.screen_to_world(screen);
        assert!(
            (wx - (cx + 100.0)).abs() < 0.01 && (wy - (cy + 60.0)).abs() < 0.01,
            "round trip landed on ({wx}, {wy})"
        );
    }

    #[test]
    fn fit_bounds_leaves_room_for_the_magnification() {
        // Zoom-to-fit has to pick a level whose *scaled* route still fits, or it
        // would run off the edge of the panel.
        let bounds = Bounds {
            min_lat: 48.10,
            max_lat: 48.20,
            min_lon: 11.50,
            max_lon: 11.70,
        };
        let mut state = MapState::new(LatLon::new(0.0, 0.0), 12, 2, 19);
        state.fit_bounds(bounds, vec2(900.0, 700.0), 40.0);
        assert_eq!(state.zoom, 12, "unscaled fit");

        let mut state = MapState::new(LatLon::new(0.0, 0.0), 12, 2, 19);
        state.scale = 2.0;
        state.fit_bounds(bounds, vec2(900.0, 700.0), 40.0);
        // The 583x437 box would fill 1166x874 once magnified, so the level drops.
        assert_eq!(state.zoom, 11, "scaled fit");
    }
}
