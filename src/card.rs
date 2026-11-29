//! A ride's card: the mark, the ride's own numbers and the route's own profile, drawn as a PNG.
//!
//! **Why it exists.** Strava's API cannot take a picture: `POST /uploads` carries the activity file and
//! nothing else, and media sits behind the partner API — so the app draws the picture and the rider hangs it
//! on the activity himself. That is also why this is a **file** and not a request, and why it is written
//! where the ride's export goes: one folder with the TCX and the picture, ready to be dragged in.
//!
//! **Why it is drawn here and not in a screen.** The picture is testable without a window — a test renders a
//! card and holds its pixels — and it is set in the face the app already carries (egui's own, taken from its
//! font definitions), so it looks like the app and no second font has to be embedded. The profile's colours
//! are the ride list's ramp and its level line, from the very same functions, so the picture and the strip
//! cannot come to disagree about what "steep" looks like.

use std::path::{Path, PathBuf};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use anyhow::{Context, Result, bail};
use image::{Rgba, RgbaImage};
use time::UtcOffset;

use crate::config::Config;
use crate::record::RideMeta;
use crate::ride::Sample;
use crate::route::profile::steepness;
use crate::ui::profile::{gradient_color, gradient_position};
use crate::ui::style::{FIELD_BG, GREY, INK};
use crate::units::Units;

/// The canvas, in pixels. 4:3 — sharp enough for a gallery or a message, small enough to mail.
pub const WIDTH: u32 = 1200;
pub const HEIGHT: u32 = 900;

/// How many columns the profile is sampled in. More than the ride list's 64, because the strip here is
/// 1072 px wide and one column is then about 6 px.
pub const COLUMNS: usize = 180;

/// The margin every part of the layout starts from.
const MARGIN: i32 = 64;
/// The mark's height; its width follows the asset's own proportions.
const LOGO_H: i32 = 132;
const HEAD_SIZE: f32 = 44.0;
const SUB_SIZE: f32 = 26.0;
const LABEL_SIZE: f32 = 24.0;
const VALUE_SIZE: f32 = 68.0;
const CAPTION_SIZE: f32 = 24.0;
const AXIS_SIZE: f32 = 22.0;
/// The hairline under the header.
const RULE_Y: i32 = 240;
/// Where the profile is plotted.
const PLOT_TOP: i32 = 664;
const PLOT_BOTTOM: i32 = 844;
/// The width of one cell of the value grid, three of which fill the content width.
const CELL_W: i32 = 382;
/// The line that means "level" in the gradient strip, as the ride list draws it (`Color32::from_gray(70)`).
const LEVEL_LINE: [u8; 3] = [70, 70, 70];
/// The amber edge along the top of a workout's prescription, in this card's pixels — thicker than the
/// thumbnail's [`crate::ui::workout`] edge because the plot here is 180 px tall rather than a row's ~40.
const PRESCRIPTION_EDGE: i32 = 3;

/// What stands where a ride has no value — a ride without a heart-rate strap has no average.
const NO_VALUE: &str = "—";

/// Where a piece of text starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Align {
    Left,
    Right,
    Centre,
}

/// One column of the profile: how high the ground was, and how steep, over one slice of the distance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Column {
    /// The height here, where the ride's samples carried one — `None` on a route without elevation.
    pub elevation_m: Option<f64>,
    /// The route's **real** gradient, not the difficulty-scaled one the trainer was sent.
    pub gradient_pct: f64,
}

/// A ride, as the card shows it: the facts as fields, the words as methods.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// The route's name, or its id where the sidecar carries none.
    pub route: String,
    /// The ride's start, written as the ride list writes it.
    pub started: String,
    pub distance_m: f64,
    pub duration_s: f64,
    pub ascent_m: f64,
    pub avg_power_w: Option<f64>,
    pub max_power_w: Option<i16>,
    pub avg_heart_rate_bpm: Option<f64>,
    /// The profile, one column per slice of the distance.
    pub columns: Vec<Column>,
    /// The **prescription** this ride was ridden to, when it was a workout: the plot then draws the load
    /// over time instead of a route's profile, because a workout has no road behind it. `None` on a route
    /// ride, and on a workout recorded before the sidecar kept the marks — those keep the route drawing.
    pub prescription: Option<crate::erg::ErgWorkout>,
    pub steep_max_pct: f64,
    /// The units the numbers are printed in — the config's, so picture and screens agree.
    pub units: Units,
}

impl Card {
    /// Read a card off one ride: the numbers from its sidecar, the shape from its journal.
    pub fn of(
        meta: &RideMeta,
        samples: &[Sample],
        steep_max_pct: f64,
        units: Units,
        offset: UtcOffset,
    ) -> Self {
        Self {
            route: meta
                .route_name
                .clone()
                .unwrap_or_else(|| meta.route_id.clone()),
            started: crate::history::format_started(meta.started_at_unix, offset),
            distance_m: meta.distance_m,
            duration_s: meta.duration_s,
            ascent_m: meta.summary.ascent_m,
            avg_power_w: meta.summary.avg_power_w,
            max_power_w: meta.summary.max_power_w,
            avg_heart_rate_bpm: meta.summary.avg_heart_rate_bpm,
            columns: columns_of(samples, COLUMNS),
            prescription: meta.prescription.clone(),
            steep_max_pct,
            units,
        }
    }

    fn distance(&self) -> String {
        self.units.format_distance(self.distance_m)
    }

    fn duration(&self) -> String {
        Units::format_duration(self.duration_s)
    }

    fn ascent(&self) -> String {
        self.units.format_elevation(self.ascent_m)
    }

    fn avg_power(&self) -> String {
        watts(self.avg_power_w.map(|watts| watts.round() as i64))
    }

    fn max_power(&self) -> String {
        watts(self.max_power_w.map(i64::from))
    }

    fn avg_heart_rate(&self) -> String {
        match self.avg_heart_rate_bpm {
            Some(bpm) => format!("{bpm:.0} bpm"),
            None => NO_VALUE.to_string(),
        }
    }

    /// The six cells, in the order they are drawn: three across, two down.
    fn cells(&self) -> [(&'static str, String); 6] {
        [
            ("distance", self.distance()),
            ("time", self.duration()),
            ("climbed", self.ascent()),
            ("avg power", self.avg_power()),
            ("max power", self.max_power()),
            ("avg heart rate", self.avg_heart_rate()),
        ]
    }

    /// The ground the route covered, for the caption beside the profile — nothing when it carried no
    /// elevation at all, because the axis would then be a scale for a picture that is not drawn.
    fn elevation_span(&self) -> Option<String> {
        let (low, high) = elevation_span(&self.columns)?;
        Some(format!(
            "{} - {}",
            self.units.format_elevation(low),
            self.units.format_elevation(high)
        ))
    }
}

fn watts(value: Option<i64>) -> String {
    match value {
        Some(watts) => format!("{watts} W"),
        None => NO_VALUE.to_string(),
    }
}

/// The profile's own floor and ceiling, over the columns that carry one.
fn elevation_span(columns: &[Column]) -> Option<(f64, f64)> {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for column in columns {
        if let Some(elevation) = column.elevation_m {
            low = low.min(elevation);
            high = high.max(elevation);
        }
    }
    (low <= high).then_some((low, high))
}

/// Sample a ride into the columns the profile is drawn from.
///
/// One column per equal slice of the **ridden** distance, holding the slice's mean elevation and mean
/// gradient. A slice the ride never reached into (a pause, a gap in the journal) carries the column before
/// it, so the picture has no holes in it — a hole would read as a cliff that is not there.
pub fn columns_of(samples: &[Sample], count: usize) -> Vec<Column> {
    if samples.is_empty() || count == 0 {
        return Vec::new();
    }
    let total = samples
        .last()
        .map(|last| last.distance_m)
        .unwrap_or(0.0)
        .max(1.0);
    let mut columns: Vec<Column> = Vec::with_capacity(count);
    let mut cursor = 0usize;
    for index in 0..count {
        let edge = (index + 1) as f64 * total / count as f64;
        let (mut gradients, mut elevations) = (0usize, 0usize);
        let (mut gradient_sum, mut elevation_sum) = (0.0f64, 0.0f64);
        while cursor < samples.len() && samples[cursor].distance_m < edge {
            let sample = &samples[cursor];
            gradient_sum += sample.gradient_real_pct;
            gradients += 1;
            if let Some(elevation) = sample.elevation_m {
                elevation_sum += elevation;
                elevations += 1;
            }
            cursor += 1;
        }
        let before = columns.last().copied();
        columns.push(Column {
            elevation_m: (elevations > 0)
                .then(|| elevation_sum / elevations as f64)
                .or_else(|| before.and_then(|column| column.elevation_m)),
            gradient_pct: if gradients > 0 {
                gradient_sum / gradients as f64
            } else {
                before.map(|column| column.gradient_pct).unwrap_or(0.0)
            },
        });
    }
    columns
}

/// Where a ride's card goes: beside the ride's export, under the name the ride's own files carry.
///
/// The export directory ([`Config::export_dir`]) is the folder for files that leave the app — the TCX the
/// end screen copies there is in it, so the picture and the file it belongs to travel together.
pub fn path_of(config: &Config, stem: &str) -> PathBuf {
    config.export_dir().join(format!("{stem}.png"))
}

/// Draw the card of one archived ride and write it, answering with the path.
///
/// `requested` is the ride's stem or **any** of its three files (`.meta.json`, `.tcx`, `.jsonl`): the rider
/// has one of them to hand, and which one this wants is not his problem. The rides live in the archive
/// ([`Config::rides_dir`]), so a bare name is enough.
pub fn write_for(config: &Config, requested: &Path) -> Result<PathBuf> {
    let stem = stem_of(requested)?;
    let dir = config.rides_dir();
    let sidecar = dir.join(format!("{stem}.meta.json"));
    let journal = dir.join(format!("{stem}.jsonl"));
    let text = std::fs::read_to_string(&sidecar)
        .with_context(|| format!("cannot read the ride's sidecar {}", sidecar.display()))?;
    let meta: RideMeta = serde_json::from_str(&text)
        .with_context(|| format!("cannot parse {}", sidecar.display()))?;
    let samples = crate::record::read_journal(&journal)?;
    let card = Card::of(
        &meta,
        &samples,
        config.profile.steep_max_pct,
        Units::from_name(&config.ui.units),
        crate::history::local_offset(),
    );
    write(&card, &path_of(config, &stem))
}

/// The ride a named file belongs to: the stem itself, or one of `….tcx`, `….jsonl`, `….meta.json`.
fn stem_of(requested: &Path) -> Result<String> {
    let name = requested
        .file_name()
        .and_then(|name| name.to_str())
        .with_context(|| format!("{} is not a ride", requested.display()))?;
    let without_sidecar = name.strip_suffix(".meta.json").unwrap_or(name);
    let stem = without_sidecar
        .rsplit_once('.')
        .map(|(before, _)| before)
        .unwrap_or(without_sidecar);
    if stem.is_empty() {
        bail!("{} is not a ride", requested.display());
    }
    Ok(stem.to_string())
}

/// Draw the card and write it as a PNG.
pub fn write(card: &Card, path: &Path) -> Result<PathBuf> {
    let image = render(card)?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    image
        .save(path)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path.to_path_buf())
}

/// Draw the card.
///
/// An `Err` when the app's own face is not in the build (a `default_fonts`-less egui): a card without its
/// words is worse than no card, so nothing is written rather than a picture of empty boxes.
pub fn render(card: &Card) -> Result<RgbaImage> {
    let font = face()
        .context("the app's own font is not in this build, so the card would have no words")?;
    let mut drawing = Drawing::new(font);

    // The header: the mark on the left, the ride on the right, one hairline under both.
    let logo = crate::ui::logo::pixels().map_err(anyhow::Error::msg)?;
    let logo_width = draw_logo(&mut drawing, &logo);
    let right = WIDTH as i32 - MARGIN;
    let room = (right - MARGIN - logo_width - 32) as f32;
    let head = fitted(&drawing, HEAD_SIZE, &card.route, room);
    drawing.text(right, 145, head, WHITE, &card.route, Align::Right);
    drawing.text(right, 192, SUB_SIZE, grey(), &card.started, Align::Right);
    drawing.rect(MARGIN, RULE_Y, right, RULE_Y + 2, rgb(FIELD_BG));

    // The numbers.
    for (index, (label, value)) in card.cells().into_iter().enumerate() {
        let (x, label_y, value_y) = cell_position(index);
        drawing.text(x, label_y, LABEL_SIZE, grey(), label, Align::Left);
        drawing.text(x, value_y, VALUE_SIZE, WHITE, &value, Align::Left);
    }

    draw_profile(&mut drawing, card);
    Ok(drawing.image)
}

/// Where one cell of the value grid sits: label baseline, and the baseline of the value under it.
fn cell_position(index: usize) -> (i32, i32, i32) {
    let column = (index % 3) as i32;
    let row = (index / 3) as i32;
    let x = MARGIN + column * CELL_W;
    let label_y = 312 + row * 180;
    (x, label_y, label_y + 86)
}

/// Draw the route's own shape, as the ride saw it.
fn draw_profile(drawing: &mut Drawing, card: &Card) {
    let plot = (MARGIN, PLOT_TOP, WIDTH as i32 - MARGIN, PLOT_BOTTOM);
    drawing.rect(plot.0, plot.1, plot.2, plot.3, rgb(FIELD_BG));

    // A workout has no road behind it: the plot draws the **prescription** — the load over time, the very
    // picture the workout's row in a list and its preview show — whenever the sidecar kept the marks.
    if let Some(workout) = &card.prescription {
        draw_workout(drawing, plot, workout);
        return;
    }

    let caption_y = PLOT_TOP - 16;
    drawing.text(
        MARGIN,
        caption_y,
        CAPTION_SIZE,
        grey(),
        "route profile",
        Align::Left,
    );
    if let Some(span) = card.elevation_span() {
        drawing.text(plot.2, caption_y, CAPTION_SIZE, grey(), &span, Align::Right);
    }

    // The distance axis under the plot: the start and the distance the ride covered.
    drawing.text(
        MARGIN,
        PLOT_BOTTOM + 28,
        AXIS_SIZE,
        grey(),
        "0",
        Align::Left,
    );
    let total = card.units.format_distance(card.distance_m);
    drawing.text(
        plot.2,
        PLOT_BOTTOM + 28,
        AXIS_SIZE,
        grey(),
        &total,
        Align::Right,
    );

    if card.columns.is_empty() {
        // A ride with no journal (recorded before there was one, or lost): say so in the plot rather than
        // leaving an empty rectangle that reads as a flat route.
        let middle = (plot.0 + plot.2) / 2;
        drawing.text(
            middle,
            PLOT_TOP + 100,
            CAPTION_SIZE,
            grey(),
            "no profile in this ride",
            Align::Centre,
        );
        return;
    }

    match elevation_span(&card.columns) {
        Some(_) => draw_elevations(drawing, plot, card),
        None => draw_gradients(drawing, plot, card),
    }
}

/// The **prescription** of a workout ride, drawn as the workout's own picture: the load over time, filled in
/// the blue wash with the amber edge — the same shape and the same two colours [`crate::ui::workout::thumb`]
/// paints in a list row, worked out by the same [`crate::ui::workout::outline`]. A workout has no road, so
/// this stands where the route's profile stands, and the axis under it is the workout's own clock.
fn draw_workout(
    drawing: &mut Drawing,
    plot: (i32, i32, i32, i32),
    workout: &crate::erg::ErgWorkout,
) {
    let (left, top, right, bottom) = plot;

    let caption_y = PLOT_TOP - 16;
    drawing.text(
        MARGIN,
        caption_y,
        CAPTION_SIZE,
        grey(),
        "workout",
        Align::Left,
    );
    drawing.text(
        right,
        caption_y,
        CAPTION_SIZE,
        grey(),
        &format!("peak {} W", workout.peak_w().round() as i64),
        Align::Right,
    );

    // The time axis: the prescription's own length, which is the clock its load is asked over.
    drawing.text(
        MARGIN,
        PLOT_BOTTOM + 28,
        AXIS_SIZE,
        grey(),
        "0",
        Align::Left,
    );
    let total = Units::format_duration(workout.duration_s());
    drawing.text(
        right,
        PLOT_BOTTOM + 28,
        AXIS_SIZE,
        grey(),
        &total,
        Align::Right,
    );

    let rect = egui::Rect::from_min_max(
        egui::pos2(left as f32, top as f32),
        egui::pos2(right as f32, bottom as f32),
    );
    let outline = crate::ui::workout::outline(workout, rect);
    if outline.len() < 2 {
        return;
    }
    let wash = rgb(crate::ui::workout::wash());
    let edge_colour = rgb(crate::ui::workout::LOAD);
    // Fill one pixel column at a time, from the outline down to the floor: the wash under the amber edge,
    // the two tones the thumbnail paints, so a workout is the same picture in a list and in the card.
    let mut at = 0usize;
    for x in left..right {
        let column = x as f32 + 0.5;
        while at + 2 < outline.len() && outline[at + 1].x <= column {
            at += 1;
        }
        let (a, b) = (outline[at], outline[at + 1]);
        let y = if (b.x - a.x).abs() < f32::EPSILON {
            a.y
        } else {
            a.y + (b.y - a.y) * ((column - a.x) / (b.x - a.x))
        };
        let y = (y.round() as i32).clamp(top, bottom);
        drawing.rect(x, y, x + 1, bottom, wash);
        drawing.rect(
            x,
            y,
            x + 1,
            (y + PRESCRIPTION_EDGE).min(bottom),
            edge_colour,
        );
    }
}

/// The shape the ground had: one filled column per slice, as high as the elevation says and coloured by the
/// gradient — the ride list's ramp, with the ride's lowest ground as the floor.
fn draw_elevations(drawing: &mut Drawing, plot: (i32, i32, i32, i32), card: &Card) {
    let (left, top, right, bottom) = plot;
    let Some((low, high)) = elevation_span(&card.columns) else {
        return;
    };
    let span = (high - low).max(1.0);
    // A little air above the summit, so the highest point is not the plot's own edge.
    let floor = bottom - ((bottom - top) as f64 * 0.08) as i32;
    let height = (floor - top) as f64;
    let y_of = |elevation: f64| (floor as f64 - (elevation - low) / span * height).round() as i32;

    let width = (right - left) as f64;
    let step = width / card.columns.len() as f64;
    let mut carried: Option<i32> = None;
    for (index, column) in card.columns.iter().enumerate() {
        let x0 = left + (index as f64 * step).round() as i32;
        let x1 = (left + ((index + 1) as f64 * step).round() as i32).max(x0 + 1);
        let Some(y) = column.elevation_m.map(y_of).or(carried) else {
            continue;
        };
        let colour = gradient_color(steepness(column.gradient_pct, card.steep_max_pct));
        drawing.rect(x0, y, x1, floor, rgb(colour));
        carried = Some(y);
    }
    drawing.rect(left, floor, right, floor + 1, LEVEL_LINE);
}

/// No elevation anywhere in the ride: draw the ride list's strip instead — the gradients around their own
/// level line, which is the same picture the route's row shows.
fn draw_gradients(drawing: &mut Drawing, plot: (i32, i32, i32, i32), card: &Card) {
    let (left, top, right, bottom) = plot;
    let base = bottom - (gradient_position(0.0) * (bottom - top) as f32).round() as i32;
    let width = (right - left) as f64;
    let step = width / card.columns.len() as f64;
    for (index, column) in card.columns.iter().enumerate() {
        let y = bottom
            - (gradient_position(column.gradient_pct) * (bottom - top) as f32).round() as i32;
        if y == base {
            // Level: the flat line is the whole picture of it, and a zero-height rectangle is nothing but
            // shapes to sort through (the same reason the ride list skips it).
            continue;
        }
        let x0 = left + (index as f64 * step).round() as i32;
        let x1 = (left + ((index + 1) as f64 * step).round() as i32).max(x0 + 1);
        let colour = gradient_color(steepness(column.gradient_pct, card.steep_max_pct));
        drawing.rect(x0, y.min(base), x1, y.max(base), rgb(colour));
    }
    drawing.rect(left, base, right, base + 1, LEVEL_LINE);
}

/// The mark, scaled to [`LOGO_H`] from the asset's own pixels.
///
/// A box average over the source rectangle each destination pixel covers, not a nearest-neighbour pick: the
/// wordmark is drawn at about three quarters of its size, and at that ratio a pick breaks up the thin
/// strokes of the letters. Answers with the width it drew.
fn draw_logo(drawing: &mut Drawing, logo: &egui::ColorImage) -> i32 {
    let (source_w, source_h) = (logo.size[0], logo.size[1]);
    if source_w < 1 || source_h < 1 {
        return 0;
    }
    let height = LOGO_H;
    let width = (height as f32 * source_w as f32 / source_h as f32).round() as i32;
    for y in 0..height {
        for x in 0..width {
            let x0 = (x as f64 * source_w as f64 / width as f64) as usize;
            let x1 = (((x + 1) as f64 * source_w as f64 / width as f64).ceil() as usize)
                .max(x0 + 1)
                .min(source_w);
            let y0 = (y as f64 * source_h as f64 / height as f64) as usize;
            let y1 = (((y + 1) as f64 * source_h as f64 / height as f64).ceil() as usize)
                .max(y0 + 1)
                .min(source_h);
            let (mut r, mut g, mut b, mut alpha, mut covered) =
                (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let pixel = logo.pixels[sy * source_w + sx];
                    let weight = pixel.a() as f32 / 255.0;
                    // Weighted by the coverage, so a partly transparent edge pixel does not drag the colour
                    // of the ones that are solid towards black.
                    r += pixel.r() as f32 * weight;
                    g += pixel.g() as f32 * weight;
                    b += pixel.b() as f32 * weight;
                    alpha += weight;
                    covered += 1.0;
                }
            }
            if alpha <= 0.0 || covered <= 0.0 {
                continue;
            }
            let colour = [
                (r / alpha).round() as u8,
                (g / alpha).round() as u8,
                (b / alpha).round() as u8,
            ];
            blend_pixel(
                &mut drawing.image,
                MARGIN + x,
                MARGIN + y,
                colour,
                alpha / covered,
            );
        }
    }
    width
}

/// The largest of the decreasing sizes at which `text` fits `room` px: a long route name shrinks rather than
/// running into the mark.
fn fitted(drawing: &Drawing, size: f32, text: &str, room: f32) -> f32 {
    let mut size = size;
    while size > LABEL_SIZE && drawing.width(size, text) > room {
        size -= 2.0;
    }
    size
}

/// The app's own face, taken from the definitions egui builds for it.
///
/// The bytes sit in the binary's read-only data (egui's fonts are compiled in), so the slice is `'static`
/// and the picture is set in the very type the screens use — no font of our own to embed, and no licence to
/// think about that the app has not already answered.
fn face() -> Option<FontRef<'static>> {
    let definitions = egui::FontDefinitions::default();
    match &definitions.font_data.get("Ubuntu-Light")?.font {
        std::borrow::Cow::Borrowed(bytes) => FontRef::try_from_slice(bytes).ok(),
        std::borrow::Cow::Owned(_) => None,
    }
}

/// The canvas, and the face the words on it are set in.
struct Drawing {
    image: RgbaImage,
    font: FontRef<'static>,
}

impl Drawing {
    fn new(font: FontRef<'static>) -> Self {
        let mut image = RgbaImage::new(WIDTH, HEIGHT);
        let background = rgba(INK);
        for pixel in image.pixels_mut() {
            *pixel = background;
        }
        Self { image, font }
    }

    /// Fill a rectangle, clipped to the canvas.
    fn rect(&mut self, left: i32, top: i32, right: i32, bottom: i32, colour: [u8; 3]) {
        for y in top.max(0)..bottom.min(HEIGHT as i32) {
            for x in left.max(0)..right.min(WIDTH as i32) {
                self.image.put_pixel(
                    x as u32,
                    y as u32,
                    Rgba([colour[0], colour[1], colour[2], 255]),
                );
            }
        }
    }

    /// Draw `text` with its **baseline** at `y`, a glyph size of `size` px — `x` being the left edge, the
    /// right edge or the middle of the line, as `align` says.
    fn text(&mut self, x: i32, y: i32, size: f32, colour: [u8; 3], text: &str, align: Align) {
        let start = match align {
            Align::Left => x as f32,
            Align::Right => x as f32 - self.width(size, text),
            Align::Centre => x as f32 - self.width(size, text) / 2.0,
        };
        let scaled = self.font.as_scaled(PxScale::from(size));
        let mut pen = start;
        for character in text.chars() {
            let id = self.font.glyph_id(character);
            if !character.is_whitespace() {
                let glyph = id.with_scale_and_position(size, ab_glyph::point(pen, y as f32));
                if let Some(outlined) = self.font.outline_glyph(glyph) {
                    let bounds = outlined.px_bounds();
                    let (left, top) = (bounds.min.x as i32, bounds.min.y as i32);
                    let image = &mut self.image;
                    outlined.draw(|gx, gy, coverage| {
                        blend_pixel(image, left + gx as i32, top + gy as i32, colour, coverage);
                    });
                }
            }
            pen += scaled.h_advance(id);
        }
    }

    /// How wide `text` is at `size` — the layout keeps the values inside their cells with it, and shrinks a
    /// long route name until it fits the header.
    fn width(&self, size: f32, text: &str) -> f32 {
        let scaled = self.font.as_scaled(PxScale::from(size));
        text.chars()
            .map(|character| scaled.h_advance(self.font.glyph_id(character)))
            .sum()
    }
}

/// Blend one glyph's coverage into a pixel.
fn blend_pixel(image: &mut RgbaImage, x: i32, y: i32, colour: [u8; 3], coverage: f32) {
    if x < 0 || y < 0 || x >= WIDTH as i32 || y >= HEIGHT as i32 {
        return;
    }
    let coverage = coverage.clamp(0.0, 1.0);
    let pixel = image.get_pixel_mut(x as u32, y as u32);
    for channel in 0..3 {
        let under = pixel[channel] as f32;
        pixel[channel] = (under + (colour[channel] as f32 - under) * coverage).round() as u8;
    }
}

/// The value colour: the screens' body text is the weak grey, and a value that matters is white.
const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

fn grey() -> [u8; 3] {
    rgb(GREY)
}

fn rgb(colour: egui::Color32) -> [u8; 3] {
    [colour.r(), colour.g(), colour.b()]
}

fn rgba(colour: egui::Color32) -> Rgba<u8> {
    Rgba([colour.r(), colour.g(), colour.b(), 255])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::RideSummary;
    use crate::record::splits::BinSplits;

    fn samples() -> Vec<Sample> {
        // A climb from 100 m to 200 m over 10 km, then flat back down to 100 m: two halves that differ,
        // which is what the drawing tests look for in the pixels.
        (0..=20)
            .map(|step| {
                let gone = step as f64 / 20.0;
                let climbing = gone <= 0.5;
                Sample {
                    wall_s: gone * 3600.0,
                    elapsed_s: gone * 3600.0,
                    distance_m: gone * 10_000.0,
                    lat: None,
                    lon: None,
                    elevation_m: Some(if climbing {
                        100.0 + gone * 2.0 * 100.0
                    } else {
                        100.0 + (1.0 - gone) * 2.0 * 100.0
                    }),
                    gradient_real_pct: if climbing { 4.0 } else { -4.0 },
                    gradient_ridden_pct: if climbing { 2.0 } else { -2.0 },
                    speed_kmh: 25.0,
                    trainer_speed_kmh: 25.0,
                    power_w: Some(200),
                    cadence_rpm: Some(85.0),
                    heart_rate_bpm: Some(140),
                    paused: false,
                }
            })
            .collect()
    }

    fn card() -> Card {
        let meta = RideMeta {
            route_id: "route-abc".into(),
            route_name: Some("Col de Test".into()),
            started_at_unix: 1_800_000_000.0,
            difficulty: 1.0,
            record_gps: true,
            total_distance_m: 10_000.0,
            distance_m: 9_870.0,
            duration_s: 3_754.0,
            bins: BinSplits::from_samples(&[], 10_000.0, 1_000.0),
            summary: RideSummary {
                samples: 21,
                avg_power_w: Some(187.4),
                max_power_w: Some(412),
                avg_cadence_rpm: Some(85.0),
                avg_heart_rate_bpm: Some(142.0),
                max_heart_rate_bpm: Some(171),
                ascent_m: 384.0,
            },
            strava: None,
            handed_over: None,
            workout: false,
            prescription: None,
            simulated: false,
        };
        Card::of(
            &meta,
            &samples(),
            10.0,
            Units::Metric,
            crate::history::local_offset(),
        )
    }

    fn pixel(image: &RgbaImage, x: i32, y: i32) -> [u8; 3] {
        let p = image.get_pixel(x as u32, y as u32);
        [p[0], p[1], p[2]]
    }

    #[test]
    fn the_canvas_is_the_size_and_the_colour_it_says() {
        let image = render(&card()).expect("the face is in this build");
        assert_eq!(image.dimensions(), (WIDTH, HEIGHT));
        assert_eq!(
            pixel(&image, WIDTH as i32 - 7, 7),
            rgb(INK),
            "the corner is the app's ink"
        );
        let colours: std::collections::HashSet<[u8; 3]> =
            image.pixels().map(|p| [p[0], p[1], p[2]]).collect();
        assert!(
            colours.len() > 40,
            "a card with a mark, words and a profile is many colours, not {}",
            colours.len()
        );
    }

    #[test]
    fn the_numbers_are_the_rides_own_and_the_units_are_the_configs() {
        let card = card();
        assert_eq!(card.distance(), "9.87 km");
        assert_eq!(card.duration(), "1:02:34");
        assert_eq!(card.ascent(), "384 m");
        assert_eq!(card.avg_power(), "187 W");
        assert_eq!(card.max_power(), "412 W");
        assert_eq!(card.avg_heart_rate(), "142 bpm");

        // A ride without a strap has no average, and the card says so rather than showing a zero.
        let mut bare = card.clone();
        bare.avg_heart_rate_bpm = None;
        bare.max_power_w = None;
        bare.units = Units::Imperial;
        assert_eq!(bare.avg_heart_rate(), NO_VALUE);
        assert_eq!(bare.max_power(), NO_VALUE);
        assert_eq!(bare.distance(), "6.13 mi", "the config's units, not ours");
        assert_eq!(bare.ascent(), "1260 ft");
    }

    #[test]
    fn the_columns_carry_the_shape_of_the_ride() {
        let columns = columns_of(&samples(), 4);
        assert_eq!(columns.len(), 4);
        assert!(columns.iter().all(|column| column.elevation_m.is_some()));
        // The first quarter of a climb from 100 m to 200 m sits around 100–150 m, the last quarter comes
        // back down, so the middle is the high point.
        let middle = columns[1].elevation_m.expect("elevation");
        assert!(
            (100.0..=200.0).contains(&middle)
                && middle > columns[0].elevation_m.expect("elevation"),
            "climbing at the start: {middle}"
        );
        assert!(
            columns[0].gradient_pct > 3.0 && columns[3].gradient_pct < -3.0,
            "up at the start, down at the end: {columns:?}"
        );

        // An empty ride is an empty profile, and not a panic.
        assert!(columns_of(&[], 4).is_empty());
        assert!(columns_of(&samples(), 0).is_empty());
    }

    #[test]
    fn the_profile_is_drawn_where_the_elevation_says() {
        let mut card = card();
        // Two levels: the first half flat and low, the second half flat and high. One quarter of the plot's
        // height above the floor is then over the high half only.
        let half = COLUMNS / 2;
        card.columns = (0..COLUMNS)
            .map(|index| Column {
                elevation_m: Some(if index < half { 100.0 } else { 200.0 }),
                gradient_pct: if index < half { 0.0 } else { 8.0 },
            })
            .collect();
        let image = render(&card).expect("the face is in this build");

        let floor = PLOT_BOTTOM - ((PLOT_BOTTOM - PLOT_TOP) as f64 * 0.08) as i32;
        let quarter = floor - (floor - PLOT_TOP) / 4;
        let plot_width = WIDTH as i32 - 2 * MARGIN;
        let (low_x, high_x) = (MARGIN + plot_width / 4, MARGIN + plot_width * 3 / 4);

        assert_eq!(
            pixel(&image, low_x, quarter),
            pixel(&image, MARGIN + 2, PLOT_TOP + 2),
            "over the low half, one quarter up, is still sky"
        );
        let high = pixel(&image, high_x, quarter);
        assert_ne!(
            high,
            pixel(&image, MARGIN + 2, PLOT_TOP + 2),
            "over the high half the ground is there"
        );
        assert_eq!(
            high,
            rgb(gradient_color(steepness(8.0, card.steep_max_pct))),
            "and it is the ramp's colour for that gradient"
        );
        // The floor line, under the lowest ground.
        assert_eq!(pixel(&image, low_x, floor), LEVEL_LINE);
    }

    #[test]
    fn a_ride_without_elevation_gets_the_strip_instead() {
        let mut card = card();
        card.columns = (0..COLUMNS)
            .map(|index| Column {
                elevation_m: None,
                gradient_pct: if index < COLUMNS / 2 { 0.0 } else { 8.0 },
            })
            .collect();
        let image = render(&card).expect("the face is in this build");
        let base = PLOT_BOTTOM - (gradient_position(0.0) * (PLOT_BOTTOM - PLOT_TOP) as f32) as i32;
        let plot_width = WIDTH as i32 - 2 * MARGIN;

        assert_eq!(
            pixel(&image, MARGIN + 2, base),
            LEVEL_LINE,
            "the level line"
        );
        assert_eq!(
            pixel(&image, MARGIN + plot_width / 4, base - 2),
            pixel(&image, MARGIN + 2, PLOT_TOP + 2),
            "a level stretch draws nothing above the line"
        );
        let steep = pixel(&image, MARGIN + plot_width * 3 / 4, base - 4);
        assert_ne!(
            steep,
            pixel(&image, MARGIN + 2, PLOT_TOP + 4),
            "the steep half is drawn"
        );
        assert_eq!(
            steep,
            rgb(gradient_color(steepness(8.0, card.steep_max_pct)))
        );
        assert!(
            card.elevation_span().is_none(),
            "and the caption promises no scale it cannot show"
        );
    }

    #[test]
    fn a_workout_card_draws_the_prescription_instead_of_a_route_profile() {
        let workout = crate::erg::parse(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n\
             0.0 150\n5.0 150\n5.0 300\n10.0 300\n[END COURSE DATA]\n",
            None,
            None,
        )
        .expect("the test's own workout parses");
        let mut with_workout = card();
        with_workout.prescription = Some(workout);
        let image = render(&with_workout).expect("the face is in this build");

        let plot_width = WIDTH as i32 - 2 * MARGIN;
        let (low_x, high_x) = (MARGIN + plot_width / 4, MARGIN + plot_width * 3 / 4);
        let low = prescription_top(&image, low_x).expect("the 150 W level is drawn");
        let high = prescription_top(&image, high_x).expect("the 300 W level is drawn");
        assert!(
            high < low,
            "the 300 W block stands above the 150 W one: {high} against {low}"
        );
        // Under the edge the fill is the workout's own wash; over the shape there is only the plate.
        assert_eq!(
            pixel(&image, low_x, low + 5),
            rgb(crate::ui::workout::wash()),
            "the same blue the workout's thumbnail fills with"
        );
        assert_eq!(pixel(&image, low_x, PLOT_TOP + 2), rgb(FIELD_BG));

        // A route ride's card draws the profile and no prescription at all.
        let route = render(&card()).expect("the face is in this build");
        assert!(
            prescription_top(&route, low_x).is_none() && prescription_top(&route, high_x).is_none(),
            "no amber edge on a route ride's card"
        );
    }

    /// The y of the prescription's amber edge at column `x`, or `None` where there is no line.
    fn prescription_top(image: &RgbaImage, x: i32) -> Option<i32> {
        (PLOT_TOP..=PLOT_BOTTOM).find(|&y| pixel(image, x, y) == rgb(crate::ui::workout::LOAD))
    }

    #[test]
    fn every_character_the_card_prints_is_in_the_face() {
        let face = face().expect("the face is in this build");
        let card = card();
        let mut text: Vec<String> = card
            .cells()
            .into_iter()
            .map(|(label, value)| format!("{label}{value}"))
            .collect();
        text.push(card.route.clone());
        text.push(card.started.clone());
        text.push("route profile".to_string());
        text.push("workout".to_string());
        text.push("peak 300 W".to_string());
        text.push("no profile in this ride".to_string());
        text.push(card.elevation_span().expect("a span"));
        text.push(card.distance());
        for line in text {
            for character in line.chars() {
                assert!(
                    face.glyph_id(character).0 != 0,
                    "{character:?} in {line:?} has no glyph in the face - it would print as an empty box"
                );
            }
        }
    }

    #[test]
    fn the_values_fit_their_cells() {
        let face = face().expect("the face is in this build");
        let drawing = Drawing::new(face);
        let mut card = card();
        // The longest a value can get in either unit system: an hour-long imperial ride.
        card.distance_m = 1_609_344.0;
        card.duration_s = 4_000.0;
        card.units = Units::Imperial;
        card.avg_heart_rate_bpm = Some(199.0);
        for (_, value) in card.cells() {
            let width = drawing.width(VALUE_SIZE, &value);
            assert!(
                width <= (CELL_W - 40) as f32,
                "{value:?} is {width} px wide and the cell is {CELL_W} px"
            );
        }
        // And a route name that is too long is shrunk until it fits — never below the label size, where it
        // would stop being readable at all.
        for (name, room) in [
            ("Col de Test", 879.0),
            ("Col de la Loze from Brides-les-Bains", 400.0),
            (
                "Mont Ventoux via Bedoin, the Gorges du Toulourenc and the summit road again",
                300.0,
            ),
        ] {
            let size = fitted(&drawing, HEAD_SIZE, name, room);
            assert!(size >= LABEL_SIZE, "{name:?} shrank to {size}");
            if size > LABEL_SIZE {
                assert!(
                    drawing.width(size, name) <= room,
                    "{name:?} at {size} px is {} px wide, over the {room} px of room",
                    drawing.width(size, name)
                );
            }
        }
    }

    #[test]
    fn a_ride_is_found_by_any_of_its_names() {
        let stem = "ride-1800000000";
        for requested in [
            stem.to_string(),
            format!("{stem}.tcx"),
            format!("{stem}.jsonl"),
            format!("{stem}.meta.json"),
            format!("/somewhere/else/{stem}.tcx"),
        ] {
            assert_eq!(
                stem_of(Path::new(&requested)).expect("a ride"),
                stem,
                "asked for {requested}"
            );
        }
        assert!(stem_of(Path::new("")).is_err(), "nothing is not a ride");
    }

    #[test]
    fn writing_a_card_leaves_the_png_it_promised() {
        let dir = std::env::temp_dir().join("rustbike-card-write");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = write(&card(), &dir.join("deep").join("card.png")).expect("write the card");
        assert!(path.exists(), "{}", path.display());
        let image = image::open(&path).expect("read it back");
        assert_eq!((image.width(), image.height()), (WIDTH, HEIGHT));
        assert!(
            std::fs::metadata(&path).expect("metadata").len() > 10_000,
            "a picture, not a blank page"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The whole path a rider takes: a ride in the archive, its card beside the export.
    #[test]
    fn the_card_of_an_archived_ride_is_written_beside_its_export() {
        let dir = std::env::temp_dir().join("rustbike-card-ride");
        let _ = std::fs::remove_dir_all(&dir);
        let rides = dir.join("rides");
        let exports = dir.join("exports");
        std::fs::create_dir_all(&rides).expect("the archive");
        let stem = "ride-1800000000";
        let meta = RideMeta {
            route_id: "route-abc".into(),
            route_name: Some("Col de Test".into()),
            started_at_unix: 1_800_000_000.0,
            difficulty: 1.0,
            record_gps: true,
            total_distance_m: 10_000.0,
            distance_m: 9_870.0,
            duration_s: 3_754.0,
            bins: BinSplits::from_samples(&[], 10_000.0, 1_000.0),
            summary: RideSummary {
                samples: 21,
                avg_power_w: Some(187.4),
                max_power_w: Some(412),
                avg_cadence_rpm: None,
                avg_heart_rate_bpm: Some(142.0),
                max_heart_rate_bpm: Some(171),
                ascent_m: 384.0,
            },
            strava: None,
            handed_over: None,
            workout: false,
            prescription: None,
            simulated: false,
        };
        std::fs::write(
            rides.join(format!("{stem}.meta.json")),
            serde_json::to_string_pretty(&meta).expect("serialise"),
        )
        .expect("write the sidecar");
        let journal = samples()
            .iter()
            .map(|sample| serde_json::to_string(sample).expect("serialise"))
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(rides.join(format!("{stem}.jsonl")), journal).expect("write the journal");

        let mut config = Config::default();
        config.paths.data_dir = dir.to_str().expect("a path").to_string();
        config.paths.export_dir = exports.to_str().expect("a path").to_string();

        // Asked for by one of its files, as a rider would name it.
        let path = write_for(&config, Path::new(&format!("{stem}.tcx"))).expect("write the card");
        assert_eq!(path.parent(), Some(exports.as_path()), "{}", path.display());
        assert!(
            image::open(&path).is_ok(),
            "a readable picture at {}",
            path.display()
        );

        // A ride that is not there is an error, and not a picture of nothing.
        assert!(write_for(&config, Path::new("ride-1.tcx")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
