//! The graph view: the ride's own numbers as lines over time.
//!
//! A rider asked for "einen liniengraph der Watt (und Puls, sowie Kadenz)", with the watts line a little
//! heavier than the others. That is the whole of the view: three lines walking left to right as the ride
//! runs — **power**, **heart rate** and **cadence** — and nothing else on the picture. It is the one view
//! that shows the *shape* of the effort instead of a place (map, distance), an amusement (arcade, glider)
//! or this instant's numbers (the telemetry bar), and it is what answers "how hard have I been going"
//! while the ride is still under way.
//!
//! **One plot, three scales.** The three lines do not share a y axis, and they cannot: watts, beats and
//! turns are three different quantities, and one axis for all three would be a lie about every one of
//! them. So each line is scaled to its own window — the smallest and largest value *it* has reached,
//! centred and given a floor span so a nearly-constant line does not turn its own sensor noise into a
//! mountain range ([`least_span`]). What the reader gets is three shapes that can be compared for
//! *their own* movement, with the legend carrying the numbers the shapes cannot: each line's name and its
//! current value in its own colour. A view that drew a common axis or a fixed range would either flatten
//! a rider's 340-watt surge against his 140 bpm or invent a scale he never rode — this one says only what
//! it knows.
//!
//! **The averaged watts are the hero.** All three measurements are drawn *raw* and alike — thin lines, the
//! power in the app's amber ([`crate::ui::style::AMBER`]) beside the heart and the legs — because a raw
//! one-second reading is noise as much as it is effort. What stands out is the **averaged** power: the same
//! amber, the heaviest line on the picture, drawn over the others, with the span the raw watts stayed inside
//! of as a band in a step-lighter background colour behind everything. So the eye reads the *trend* first
//! and the raw wiggle second, and the band says how far the ride was swinging inside that average. Nothing
//! is filled from the bottom: a filled area would swallow the two lines it crosses.
//!
//! **Every line is drawn soft.** A polyline through one-second samples is a saw, not a curve, so each line
//! is rounded through its own points before it is painted ([`smooth`]): a monotone cubic through them, cut
//! into pieces no longer than [`CURVE_STEP_PX`]. It goes *through* every value that was ridden — the curve is
//! a drawing of the data, not a second guess at it — and the slope is limited at every point so it can never
//! swing past them either: a peak drawn would have to be a peak that was pedalled.
//!
//! **A session's prescription joins the picture** when the ride is following one ([`Graph::target`]): the
//! same amber the power is, **dashed**, on the power's own scale — the colour says "watts", the dash says
//! "asked for, not ridden", and one scale is what lets a rider read "did I hold it" off the two lines at
//! once.
//!
//! **The whole ride, growing.** The x axis is the ride's own moving time ([`Sample::elapsed_s`]) from its
//! start to now, so the picture is the ride so far and only the right edge moves. The samples come from the
//! recorder — the one owner of the ride's history, written at one hertz — and a ride whose values are
//! missing (no power meter, no belt) simply has no line for them: a gap in a line says "not measured",
//! where a line drawn through zero would say something false about the ride.

use egui::{Align2, Color32, FontId, Pos2, Rect, Shape, Stroke};

use crate::ride::Sample;
use crate::units::Units;

/// The power line: the app's amber, and the view's one hero — the heaviest line, with its area filled.
const POWER: Color32 = crate::ui::style::AMBER;
/// The heart-rate line: the fault red, which is the colour a heart already has on every other screen.
const HEART: Color32 = crate::ui::style::FAULT;
/// The cadence line. A pale blue of its own rather than [`crate::ui::style::BLUE`]: that navy is the
/// app's *position* colour (the map's marker, the picked route), and a third meaning on it would read as
/// "this is where I am" rather than "these are my legs" — and a hairline navy on the dark page is hard to
/// find at all.
const CADENCE: Color32 = Color32::from_rgb(120, 200, 235);

/// How heavy each line is drawn: the averaged power is the one heavy line, and every raw measurement —
/// the power included — is one of the thin ones.
const POWER_WIDTH: f32 = 3.0;
const THIN_WIDTH: f32 = 1.6;
/// The window the average and the band are taken over, in seconds: a quarter of a minute is long enough
/// that the line is the *trend* rather than the noise of one pedal stroke, and short enough that an
/// interval change is followed within a few seconds instead of being smeared over the whole climb.
const SMOOTH_S: f64 = 15.0;
/// The band behind the average: the page's own tone, a step lighter — a background, not a second line, so
/// the raw watts inside it stay the readable thing and the band reads as "the ride was swinging *here*".
const BAND: Color32 = Color32::from_gray(48);

/// How finely a curve is cut into pieces on its way to being drawn: no longer than this many pixels each,
/// and never more than [`CURVE_MOST_STEPS`] pieces for one segment — which is also what keeps a sub-pixel
/// segment from being cut at all (a four-hour ride is fourteen thousand segments, and most of them are
/// shorter than one pixel).
const CURVE_STEP_PX: f32 = 5.0;
const CURVE_MOST_STEPS: usize = 32;

/// The window each line is scaled to is at least this wide, so a flat line stays flat. Watts get the
/// widest floor (a ride swings far more in power than in pulse), cadence the narrowest.
const POWER_LEAST_W: f64 = 100.0;
const HEART_LEAST_BPM: f64 = 40.0;
const CADENCE_LEAST_RPM: f64 = 20.0;

/// The band at the top that carries the legend, and the strip at the bottom the time captions keep.
/// Both are *taken out* of the plot rather than drawn over it, so no line ends up half behind a word.
const LEGEND_H: f32 = 30.0;
const AXIS_H: f32 = 22.0;
/// The air between the plot and the window's edge, left and right: a line that touches the rim reads as
/// cut off rather than as beginning and ending.
const PAD_X: f32 = 10.0;

/// The tallest the picture is allowed to grow.
///
/// The view is handed whatever the middle of the window has left, and on a tall monitor that is more than a
/// thousand pixels against about as much width — a plot stretched into a slab, read up a wall instead of
/// along a line. Past this the picture keeps its height and the pane's spare height is left as **air above
/// and below it** ([`picture_area`] centres it), so a taller window gives the rider the same graph rather
/// than a taller one. The width is not capped: the x axis is time, and more of it is more ride.
const MAX_H: f32 = 620.0;

/// The rectangle the graph is drawn in: the pane's own width, its height no taller than [`MAX_H`], and that
/// height **centred** in what the pane offers.
fn picture_area(area: Rect) -> Rect {
    let height = area.height().min(MAX_H);
    Rect::from_center_size(area.center(), egui::vec2(area.width(), height))
}

/// The legend's own pieces: the little line that carries a series' colour, and the gaps between the
/// entries — a caption has to be read at riding distance, so they are not stingy.
const SWATCH_W: f32 = 22.0;
const SWATCH_GAP: f32 = 7.0;
const ENTRY_GAP: f32 = 22.0;
const LEGEND_PT: f32 = 16.0;
const AXIS_PT: f32 = 14.0;

/// The load a session **prescribes** — drawn dashed, because it is not a measurement: the same amber the
/// watts are, and a dash that says "asked for". Its dashes are long enough to read as a line rather than as
/// a dotted trail at riding distance.
const TARGET_WIDTH: f32 = 1.6;
const TARGET_DASH_PX: f32 = 7.0;
const TARGET_GAP_PX: f32 = 5.0;

/// A caption smaller than this is not worth reading off the bike — the ride's own rule for its captions
/// (`distance.rs` writes the same floor), checked here where it is written.
const _: () = assert!(
    LEGEND_PT >= 15.0,
    "the graph's legend has to be readable from the bike"
);

/// The plot's furniture: the gridlines, the axis captions, and the ink of the legend's words.
const GRID: Color32 = Color32::from_gray(70);
const INK: Color32 = Color32::from_gray(210);
const DIM: Color32 = Color32::from_gray(150);

/// What the graph draws: the ride's samples, in order — and, on a workout ride, the load the session
/// prescribes over the same clock.
#[derive(Debug, Clone, Copy)]
pub struct Graph<'a> {
    pub samples: &'a [Sample],
    /// The workout the ride is following, when it is following one. Drawn as the same amber line the power
    /// is, but **dashed**: the colour says "watts", the dash says "this is what was asked for, not what was
    /// ridden".
    pub target: Option<&'a crate::erg::ErgWorkout>,
}

/// One of the three lines: what it is called, what it is measured in, how it is drawn, and the points it
/// walks through — `(moving seconds, value)`, in the order the ride laid them down.
struct Trace {
    name: &'static str,
    unit: &'static str,
    colour: Color32,
    width: f32,
    /// The floor on this line's own window (see the module note).
    least: f64,
    points: Vec<(f64, f64)>,
}

/// Draw the ride's power, heart rate and cadence over time into the space the view is given.
pub fn show(ui: &mut egui::Ui, graph: &Graph) {
    let area = picture_area(ui.available_rect_before_wrap());
    let painter = ui.painter_at(area);

    let traces = traces(graph.samples);
    let (t0, t1) = time_span(graph.samples);
    let power = &traces[0];
    // The power's own window, worked out once: the band, the raw line and the average all live inside it,
    // so all three share one scale and cannot drift apart — and the **prescription** joins them, because a
    // rider reads "did I hold it" by comparing his line with the one he was asked for, and two scales would
    // make that impossible.
    let target = graph.target.map(|workout| target_points(workout, t0, t1));
    let target_now = graph.target.map(|workout| workout.target_w_at(t1));
    let mut scaled = power.points.clone();
    if let Some(points) = &target {
        scaled.extend(points.iter().copied());
    }
    let scale = window(&scaled, power.least);
    let stats = window_stats(&power.points, SMOOTH_S);

    let legend = Rect::from_min_size(area.min, egui::vec2(area.width(), LEGEND_H));
    let plot = Rect::from_min_max(
        egui::pos2(area.min.x + PAD_X, legend.max.y),
        egui::pos2(area.max.x - PAD_X, area.max.y - AXIS_H),
    );
    if plot.width() < 40.0 || plot.height() < 40.0 {
        return; // no room for a plot, let alone for three lines in it
    }

    // The band goes down first of all — under the gridlines and under every line — because it is a
    // background, not a curve: what it says is "the watts were swinging between here and here".
    if let Some((bottom, top)) = scale
        && stats.len() >= 2
    {
        let at = |t: f64, v: f64| egui::pos2(x_of(t, t0, t1, plot), y_of(v, bottom, top, plot));
        let highs: Vec<Pos2> = stats
            .iter()
            .map(|&(t, _, _, band_hi)| at(t, band_hi))
            .collect();
        let lows: Vec<Pos2> = stats
            .iter()
            .map(|&(t, _, band_lo, _)| at(t, band_lo))
            .collect();
        // The two edges are rounded **together**: they are one shape, and rounding them one after the other
        // gives two curves of different lengths (see `smooth_pair`).
        let (highs, lows) = smooth_pair(&highs, &lows);
        painter.add(Shape::mesh(band_mesh(&highs, &lows, BAND)));
    }

    draw_grid(&painter, plot, t0, t1);
    draw_legend(&painter, legend, &traces, target_now);

    // The three raw measurements, drawn alike and thin. The legs and the heart go down first, so the
    // power — the line the rider asked about — is never crossed over by them.
    for trace in [&traces[2], &traces[1], &traces[0]] {
        if let Some((lo, hi)) = window(&trace.points, trace.least)
            && trace.points.len() >= 2
        {
            let points: Vec<Pos2> = trace
                .points
                .iter()
                .map(|(t, v)| egui::pos2(x_of(*t, t0, t1, plot), y_of(*v, lo, hi, plot)))
                .collect();
            painter.add(Shape::line(
                smooth(&points),
                Stroke::new(trace.width, trace.colour),
            ));
        }
    }

    // The prescription, **dashed** and in the power's own amber: over the measurements, under the heavy
    // average. The colour says "watts"; the dash is what says "asked for, not ridden".
    if let Some((bottom, top)) = scale
        && let Some(points) = &target
        && points.len() >= 2
    {
        let path: Vec<Pos2> = points
            .iter()
            .map(|(at_s, watts)| {
                egui::pos2(x_of(*at_s, t0, t1, plot), y_of(*watts, bottom, top, plot))
            })
            .collect();
        painter.extend(Shape::dashed_line(
            &path,
            Stroke::new(TARGET_WIDTH, POWER),
            TARGET_DASH_PX,
            TARGET_GAP_PX,
        ));
    }

    // And the hero, laid down last and heaviest: not the power the ride flickered at, but the power it
    // *held*. Every average lies inside the band by construction, so it never leaves its own window.
    if let Some((bottom, top)) = scale
        && stats.len() >= 2
    {
        let points: Vec<Pos2> = stats
            .iter()
            .map(|&(t, average, _, _)| {
                egui::pos2(x_of(t, t0, t1, plot), y_of(average, bottom, top, plot))
            })
            .collect();
        painter.add(Shape::line(
            smooth(&points),
            Stroke::new(POWER_WIDTH, POWER),
        ));
    }
}

/// The three traces, in the order the legend names them and the plot draws them (all raw; the averaged
/// power is drawn on top of them, out of the first trace's own points).
fn traces(samples: &[Sample]) -> [Trace; 3] {
    [
        Trace {
            name: "Power",
            unit: "W",
            colour: POWER,
            width: THIN_WIDTH,
            least: POWER_LEAST_W,
            points: trace(samples, |s| s.power_w.map(f64::from)),
        },
        Trace {
            name: "Heart",
            unit: "bpm",
            colour: HEART,
            width: THIN_WIDTH,
            least: HEART_LEAST_BPM,
            points: trace(samples, |s| s.heart_rate_bpm.map(f64::from)),
        },
        Trace {
            name: "Cadence",
            unit: "rpm",
            colour: CADENCE,
            width: THIN_WIDTH,
            least: CADENCE_LEAST_RPM,
            points: trace(samples, |s| s.cadence_rpm),
        },
    ]
}

/// Pull one value out of every sample that carries it — a sample that does not (a ride without that
/// sensor) is *left out* rather than drawn as zero, which is the whole point of the gaps.
fn trace(samples: &[Sample], value: impl Fn(&Sample) -> Option<f64>) -> Vec<(f64, f64)> {
    samples
        .iter()
        .filter_map(|sample| {
            let v = value(sample)?;
            (sample.elapsed_s.is_finite() && v.is_finite()).then_some((sample.elapsed_s, v))
        })
        .collect()
}

/// The ride's moving time as `(first, last)`, in seconds — the span the x axis runs over. A ride with no
/// samples (the first second, a recorder that could not open) gets a minute so the axis still has a shape.
fn time_span(samples: &[Sample]) -> (f64, f64) {
    let times: Vec<f64> = samples
        .iter()
        .map(|s| s.elapsed_s)
        .filter(|t| t.is_finite())
        .collect();
    match (times.first(), times.last()) {
        (Some(&first), Some(&last)) if last > first => (first, last),
        _ => (0.0, 60.0),
    }
}

/// A line's own window on the plot: `(bottom, top)`, centred on what it has actually read and at least
/// [`Trace::least`] wide.
///
/// Centred rather than zero-based on purpose: pulse and cadence never start at zero, so an axis anchored
/// at zero would press both of them against the top of the picture and hide the very movement the view
/// exists to show. The floor keeps a flat line flat — without it, a constant 180 W would be drawn as its
/// own sensor noise blown up to the full height.
fn window(points: &[(f64, f64)], least: f64) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &(_, v) in points {
        lo = lo.min(v);
        hi = hi.max(v);
    }
    if !lo.is_finite() || !hi.is_finite() {
        return None;
    }
    let mid = (lo + hi) / 2.0;
    let half = ((hi - lo) / 2.0).max(least / 2.0);
    Some((mid - half, mid + half))
}

/// The ride's power, averaged over a window — and the span the raw values stayed inside of over that same
/// window — as `(moving seconds, average, lowest, highest)`, one entry per raw sample.
///
/// The window is **centred** on each sample rather than trailing it: the picture is built from the whole
/// ride at once, so a trailing window would drag the average a full window behind the surge a rider is
/// watching in the moment it happens. The two ends of the ride are the exception — their window is cut
/// short by the data that exists — and that is wanted, not a defect: it is what keeps the average following
/// the watts at the live edge instead of lagging there.
///
/// The two pointers walk the sorted points once (`start` only ever moves forward, `end` likewise), so the
/// whole series costs one pass of a window's width and not a scan of every point for every point — a
/// four-hour ride is fourteen thousand samples, and this runs every frame.
fn window_stats(points: &[(f64, f64)], window_s: f64) -> Vec<(f64, f64, f64, f64)> {
    let half = window_s / 2.0;
    let mut out = Vec::with_capacity(points.len());
    let (mut start, mut end) = (0usize, 0usize);
    for &(t, _) in points {
        while start < points.len() && points[start].0 < t - half {
            start += 1;
        }
        while end < points.len() && points[end].0 <= t + half {
            end += 1;
        }
        // A gap in the samples can leave the window empty; then there is nothing to average here at all.
        let stop = end.max(start);
        if start >= stop {
            continue;
        }
        let (mut sum, mut count) = (0.0, 0usize);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &(_, value) in &points[start..stop] {
            sum += value;
            count += 1;
            lo = lo.min(value);
            hi = hi.max(value);
        }
        out.push((t, sum / count as f64, lo, hi));
    }
    out
}

/// How many pieces a segment is cut into: by its **drawn** length, so a steep bit gets more points than a
/// flat one and the curve stays round where it actually turns. Never zero, and never absurd.
fn cut_count(from: Pos2, to: Pos2) -> usize {
    (((to - from).length() / CURVE_STEP_PX).ceil() as usize).clamp(1, CURVE_MOST_STEPS)
}

/// Round a polyline's corners into a **curve that still goes through every point it was given** — a
/// monotone cubic (Fritsch–Carlson), sampled into pieces short enough to look round.
///
/// Interpolating and not approximating: every point of the ride appears in the result, so the picture is of
/// the watts that were ridden and not of a fitted line through them. And *monotone*: the slope at each point
/// is limited to three times the smaller of the two slopes beside it (zero at a turning point), which is the
/// classic condition under which such a curve can never swing past its own data. A peak drawn above the peak
/// that was pedalled would be a lie about the ride, and it is exactly what an ordinary Catmull-Rom spline
/// does at a sharp one.
///
/// The pieces are cut by their drawn length ([`CURVE_STEP_PX`]) and not by a fixed count per segment: two
/// samples a pixel apart are already a straight line, and cutting them further would only cost triangles.
pub(crate) fn smooth(points: &[Pos2]) -> Vec<Pos2> {
    round(points, &segment_steps(points))
}

/// Two polylines rounded **through the same pieces** — the band's own two edges, which are drawn as one
/// shape ([`band_mesh`]) and therefore have to come out the same length.
///
/// They cannot be smoothed one after the other: how many pieces a segment is cut into depends on how long
/// that segment is *on screen*, and the band's high curve and its low curve are not the same shape — so
/// rounding them separately gives two curves of different lengths, and a mesh built from those walks off the
/// end of the shorter one. (That is a real crash, found by riding: `index out of bounds: the len is 292 but
/// the index is 292`.) One cut for both, taken from whichever of the two segments is longer, keeps the
/// detail of each and makes the length equal by construction.
fn smooth_pair(highs: &[Pos2], lows: &[Pos2]) -> (Vec<Pos2>, Vec<Pos2>) {
    if highs.len() != lows.len() || highs.len() < 3 {
        return (highs.to_vec(), lows.to_vec());
    }
    let steps: Vec<usize> = highs
        .windows(2)
        .zip(lows.windows(2))
        .map(|(high, low)| cut_count(high[0], high[1]).max(cut_count(low[0], low[1])))
        .collect();
    (round(highs, &steps), round(lows, &steps))
}

/// How many pieces each segment of a polyline is cut into.
fn segment_steps(points: &[Pos2]) -> Vec<usize> {
    points
        .windows(2)
        .map(|pair| cut_count(pair[0], pair[1]))
        .collect()
}

/// The rounding itself: the same job for one curve and for a pair of them, with the piece counts handed in so
/// that the caller decides how finely it is cut (see [`smooth_pair`]).
fn round(points: &[Pos2], steps: &[usize]) -> Vec<Pos2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    // The slope of the straight line between each pair — in pixels, which is fine: the drawing is what is
    // being rounded, and pixels are where the curve has to look round.
    let secants: Vec<f32> = points
        .windows(2)
        .map(|pair| {
            let dx = pair[1].x - pair[0].x;
            if dx.abs() < f32::EPSILON {
                0.0
            } else {
                (pair[1].y - pair[0].y) / dx
            }
        })
        .collect();
    let last = points.len() - 1;
    let mut slopes = vec![0.0f32; points.len()];
    slopes[0] = secants[0];
    slopes[last] = secants[last - 1];
    for i in 1..last {
        slopes[i] = limit_slope(
            (secants[i - 1] + secants[i]) / 2.0,
            secants[i - 1],
            secants[i],
        );
    }

    let mut out = Vec::with_capacity(points.len() * 2);
    out.push(points[0]);
    for i in 0..last {
        let (from, to) = (points[i], points[i + 1]);
        let h = to.x - from.x;
        if h.abs() < f32::EPSILON {
            out.push(to);
            continue;
        }
        let pieces = steps.get(i).copied().unwrap_or(1).max(1);
        for step in 1..pieces {
            let t = step as f32 / pieces as f32;
            let (t2, t3) = (t * t, t * t * t);
            // The cubic Hermite basis, with the two limited slopes as its slopes.
            let y = (2.0 * t3 - 3.0 * t2 + 1.0) * from.y
                + (t3 - 2.0 * t2 + t) * h * slopes[i]
                + (-2.0 * t3 + 3.0 * t2) * to.y
                + (t3 - t2) * h * slopes[i + 1];
            out.push(egui::pos2(from.x + t * h, y));
        }
        // The point itself, exactly, at the end of the piece: no rounding on the data.
        out.push(to);
    }
    out
}

/// Cap a slope so the curve through it cannot overshoot: the classic Fritsch–Carlson limit — zero where the
/// two slopes disagree (a peak is a peak, not a ramp through it), and never more than three times the
/// smaller of them.
fn limit_slope(slope: f32, before: f32, after: f32) -> f32 {
    if before * after <= 0.0 {
        return 0.0;
    }
    let bound = 3.0 * before.abs().min(after.abs());
    slope.clamp(-bound, bound)
}

/// The prescribed load over the span the graph draws, as `(moving seconds, watts)` — read off the workout's
/// own segments rather than sampled once a second, so a **step** is drawn as the vertical step it is and a
/// ramp as the slope it is.
///
/// Insertion order is kept among equal times (the sort is stable), which is what makes a step come out as a
/// vertical line instead of as a two-second diagonal.
fn target_points(workout: &crate::erg::ErgWorkout, t0: f64, t1: f64) -> Vec<(f64, f64)> {
    let mut points = vec![(t0, workout.target_w_at(t0))];
    for segment in workout.segments() {
        if segment.end_s <= t0 || segment.start_s >= t1 {
            continue;
        }
        for at_s in [segment.start_s.max(t0), segment.end_s.min(t1)] {
            points.push((at_s, workout.target_w_at(at_s)));
        }
    }
    points.push((t1, workout.target_w_at(t1)));
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points
}

/// Where a moving time stands on the plot, and where a value stands in its own window. Both clamp: a
/// line never draws outside the box it was given.
fn x_of(t: f64, t0: f64, t1: f64, plot: Rect) -> f32 {
    let span = (t1 - t0).max(f64::EPSILON);
    let f = ((t - t0) / span).clamp(0.0, 1.0) as f32;
    plot.min.x + plot.width() * f
}

fn y_of(value: f64, lo: f64, hi: f64, plot: Rect) -> f32 {
    let span = (hi - lo).max(f64::EPSILON);
    let f = ((value - lo) / span).clamp(0.0, 1.0) as f32;
    plot.max.y - plot.height() * f
}

/// The band between a window's high and low curve, as triangles.
///
/// A mesh and not a filled path: the band's edges are two curves that are not convex (every peak and every
/// trough breaks them), and a single filled polygon of a shape like that tessellates into visible slivers.
/// Two triangles per segment is exact and has no such failure. It is handed the two curves rather than
/// their values, so it cannot be placed out of step with the lines that come from the same window.
///
/// The two curves are walked **together** (`zip`), never by index: they are supposed to be the same length
/// (the caller rounds them as a pair), and the day they are not, the picture loses a triangle instead of the
/// ride being lost to a panic. The assertion is there so that the tests catch it rather than the rider.
///
/// Shared with the workout strip ([`crate::ui::workout`]), which fills the work a session prescribes down to
/// the floor: the same job — an area between two polylines — and so the same triangles.
pub(crate) fn band_mesh(highs: &[Pos2], lows: &[Pos2], colour: Color32) -> egui::epaint::Mesh {
    debug_assert_eq!(
        highs.len(),
        lows.len(),
        "the band's two edges are not the same shape"
    );
    let mut mesh = egui::epaint::Mesh::default();
    for (pair_high, pair_low) in highs.windows(2).zip(lows.windows(2)) {
        let (high_a, high_b) = (pair_high[0], pair_high[1]);
        let (low_a, low_b) = (pair_low[0], pair_low[1]);
        let first = mesh.vertices.len() as u32;
        for point in [high_a, high_b, low_b, low_a] {
            mesh.colored_vertex(point, colour);
        }
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first, first + 2, first + 3);
    }
    mesh
}

/// The gridlines and the time captions under them: a horizontal rail every quarter of the height (the
/// shapes are read against the gaps), and a vertical one at each round span of the ride's own clock.
fn draw_grid(painter: &egui::Painter, plot: Rect, t0: f64, t1: f64) {
    for i in 0..=4 {
        let y = plot.min.y + plot.height() * (i as f32 / 4.0);
        painter.line_segment(
            [egui::pos2(plot.min.x, y), egui::pos2(plot.max.x, y)],
            Stroke::new(1.0, GRID),
        );
    }
    let step = time_step(t1 - t0);
    let mut at = (t0 / step).ceil() * step;
    while at <= t1 + 1e-6 {
        let x = x_of(at, t0, t1, plot);
        painter.line_segment(
            [egui::pos2(x, plot.min.y), egui::pos2(x, plot.max.y)],
            Stroke::new(1.0, GRID),
        );
        painter.text(
            egui::pos2(x, plot.max.y + 3.0),
            Align2::CENTER_TOP,
            Units::format_duration(at),
            FontId::proportional(AXIS_PT),
            DIM,
        );
        at += step;
    }
}

/// The round span between the time gridlines: 15 s, then a minute, two, five, a quarter of an hour, half
/// an hour, an hour — whose count comes closest to six, so a half-hour ride and a four-hour one both read
/// at a glance and the captions stay round (`distance.rs`'s own rule for its kilometre ticks).
///
/// Shared with the workout strip's axis ([`crate::ui::workout`]): a workout and a ride are read off one
/// kind of ruler.
pub(crate) fn time_step(span_s: f64) -> f64 {
    const CANDIDATES: [f64; 9] = [
        15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1_800.0, 3_600.0,
    ];
    if !span_s.is_finite() || span_s <= 0.0 {
        return 60.0;
    }
    let mut best = CANDIDATES[0];
    let mut best_miss = f64::INFINITY;
    for step in CANDIDATES {
        let miss = (span_s / step - 6.0).abs();
        if miss < best_miss {
            best_miss = miss;
            best = step;
        }
    }
    best
}

/// The legend: one entry per line — its colour as a little line, then its name and the value it is at
/// *now* (the last sample that carried it), so the numbers the independent scales cannot show are still
/// on the picture. A value the ride never measured is a dash, not a zero.
///
/// The prescription earns an entry of its own when there is one, with the **dashed** mark its line wears:
/// two amber lines that differ only in style would be a coin toss for whoever is looking at them.
fn draw_legend(
    painter: &egui::Painter,
    legend: Rect,
    traces: &[Trace; 3],
    target_now: Option<f64>,
) {
    let y = legend.center().y;
    let mut x = legend.min.x;
    for trace in traces {
        painter.line_segment(
            [egui::pos2(x, y), egui::pos2(x + SWATCH_W, y)],
            Stroke::new(trace.width, trace.colour),
        );
        x += SWATCH_W + SWATCH_GAP;
        let galley =
            painter.layout_no_wrap(legend_text(trace), FontId::proportional(LEGEND_PT), INK);
        let size = galley.size();
        painter.galley(egui::pos2(x, y - size.y / 2.0), galley, INK);
        x += size.x + ENTRY_GAP;
    }
    if let Some(watts) = target_now {
        let dash = (SWATCH_W - TARGET_GAP_PX) / 2.0;
        for offset in [0.0, dash + TARGET_GAP_PX] {
            painter.line_segment(
                [egui::pos2(x + offset, y), egui::pos2(x + offset + dash, y)],
                Stroke::new(TARGET_WIDTH, POWER),
            );
        }
        x += SWATCH_W + SWATCH_GAP;
        let galley = painter.layout_no_wrap(
            format!("Target {watts:.0} W"),
            FontId::proportional(LEGEND_PT),
            INK,
        );
        let size = galley.size();
        painter.galley(egui::pos2(x, y - size.y / 2.0), galley, INK);
    }
}

/// What one legend entry says: the line's name, and the last value it reached — a dash where the ride
/// never carried one.
fn legend_text(trace: &Trace) -> String {
    match trace.points.last() {
        Some(&(_, value)) => format!("{} {:.0} {}", trace.name, value, trace.unit),
        None => format!("{} - {}", trace.name, trace.unit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::style::headless_context;

    /// One sample, taken `elapsed_s` into the ride. The route-shaped fields are fixed: this view reads
    /// only the three the rider asked for and the clock.
    fn sample(
        elapsed_s: f64,
        power_w: Option<i16>,
        cadence_rpm: Option<f64>,
        hr: Option<u16>,
    ) -> Sample {
        Sample {
            wall_s: elapsed_s,
            elapsed_s,
            distance_m: elapsed_s * 8.0,
            lat: None,
            lon: None,
            elevation_m: None,
            gradient_real_pct: 0.0,
            gradient_ridden_pct: 0.0,
            speed_kmh: 28.8,
            trainer_speed_kmh: 28.8,
            power_w,
            cadence_rpm,
            heart_rate_bpm: hr,
            paused: false,
        }
    }

    /// A steady ride: one sample a second for `seconds`, every value present.
    fn steady(seconds: u32, power: i16, cadence: f64, hr: u16) -> Vec<Sample> {
        (0..=seconds)
            .map(|s| sample(f64::from(s), Some(power), Some(cadence), Some(hr)))
            .collect()
    }

    /// A ride whose power, cadence and pulse all swing, so every line really has a shape to draw.
    fn swinging(seconds: u32) -> Vec<Sample> {
        (0..=seconds)
            .map(|s| {
                let t = f64::from(s);
                let wave = (t / 10.0).sin();
                sample(
                    t,
                    Some((180.0 + 120.0 * wave) as i16),
                    Some(85.0 + 12.0 * wave),
                    Some((140.0 + 20.0 * wave) as u16),
                )
            })
            .collect()
    }

    /// A ride with the watts **jerking** the way a shifting test ride does: a random walk, so the band's
    /// high and low curve each wiggle with their own amplitude instead of following one sine.
    fn jerky(seconds: u32) -> Vec<Sample> {
        let mut seed = 0x5eed_1234_9abc_def0u64;
        let mut power = 180.0f64;
        (0..=seconds)
            .map(|s| {
                seed = seed
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                let unit = ((seed >> 33) as f64 / f64::from(1u32 << 31)) - 0.5;
                power = (power + unit * 120.0).clamp(60.0, 420.0);
                sample(f64::from(s), Some(power as i16), Some(85.0), Some(150))
            })
            .collect()
    }

    /// A frame of the graph, drawn through a bare `egui::Context` — no window, no GPU.
    fn draw(samples: &[Sample]) -> egui::FullOutput {
        draw_with(samples, None)
    }

    /// The same frame in a window of a given size: the app's own window is larger than the tests' little one,
    /// and how many pieces a line is cut into depends on how many pixels a segment spans.
    fn draw_in_window(samples: &[Sample], width: f32, height: f32) -> egui::FullOutput {
        draw_sized(samples, None, width, height)
    }

    /// The same frame on a **workout** ride, where the session's prescription joins the picture.
    fn draw_with(samples: &[Sample], target: Option<&crate::erg::ErgWorkout>) -> egui::FullOutput {
        draw_sized(samples, target, 1000.0, 500.0)
    }

    /// The frame itself, at whatever size the test needs.
    fn draw_sized(
        samples: &[Sample],
        target: Option<&crate::erg::ErgWorkout>,
        width: f32,
        height: f32,
    ) -> egui::FullOutput {
        let ctx = headless_context();
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(width, height),
                )),
                ..Default::default()
            },
            |ui| show(ui, &Graph { samples, target }),
        );
        output.textures_delta.clear();
        output
    }

    /// A workout for the target-line tests, written the way a file writes one.
    fn workout(file: &str) -> crate::erg::ErgWorkout {
        let text = format!(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n{file}[END COURSE DATA]\n"
        );
        crate::erg::parse(&text, None, None).expect("the test's own workout parses")
    }

    /// A tall pane does not give a tall graph. Past [`MAX_H`] the picture keeps its height and the pane's
    /// spare height is left as **air above and below it** — a 1440 px monitor otherwise stretches a plot of
    /// one-second samples into a slab, read up a wall instead of along a line. A pane under the cap is left
    /// exactly as it was, so nothing changes on a small window.
    #[test]
    fn a_tall_pane_does_not_stretch_the_graph() {
        let pane = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 1400.0));
        let area = picture_area(pane);
        assert_eq!(area.height(), MAX_H, "no taller than the cap");
        assert_eq!(area.width(), pane.width(), "the width is the pane's own");
        assert_eq!(
            area.center(),
            pane.center(),
            "centred, so the spare height is split above and below"
        );

        let short = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 300.0));
        assert_eq!(
            picture_area(short),
            short,
            "a pane under the cap is handed on untouched"
        );

        // …and the drawing follows the same rectangle: the heavy average never reaches the air.
        let output = draw_sized(&swinging(180), None, 1200.0, 1400.0);
        let heavy = lines(&output, POWER)
            .into_iter()
            .find(|(width, _)| *width == POWER_WIDTH)
            .expect("the averaged watts are drawn");
        let (top, bottom) = (area.min.y + LEGEND_H, area.max.y - AXIS_H);
        let outside: Vec<f32> = heavy
            .1
            .iter()
            .map(|point| point.y)
            .filter(|y| *y < top || *y > bottom)
            .collect();
        assert!(
            outside.is_empty(),
            "the line stays inside the capped plot {top}..{bottom}: {outside:?}"
        );
    }

    /// Every line the view painted in `colour`, as `(width, points)` — so the tests argue about the
    /// drawing rather than about the constants that placed it.
    fn lines(output: &egui::FullOutput, colour: Color32) -> Vec<(f32, Vec<Pos2>)> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Path(path)
                    if matches!(path.stroke.color, egui::epaint::ColorMode::Solid(c) if c == colour) =>
                {
                    Some((path.stroke.width, path.points.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// Where in the frame each of `colour`'s lines was painted, in paint order — what is laid down last is
    /// on top. A colour can have more than one line (the amber has two: the raw watts and their average).
    fn path_indices(output: &egui::FullOutput, colour: Color32) -> Vec<usize> {
        output
            .shapes
            .iter()
            .enumerate()
            .filter_map(|(index, clipped)| match &clipped.shape {
                egui::Shape::Path(path)
                    if matches!(path.stroke.color, egui::epaint::ColorMode::Solid(c) if c == colour) =>
                {
                    Some(index)
                }
                _ => None,
            })
            .collect()
    }

    /// All the words the view painted, as `(text, size)`.
    fn texts(output: &egui::FullOutput) -> Vec<(String, f32)> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_string(),
                    text.galley.job.sections[0].format.font_id.size,
                )),
                _ => None,
            })
            .collect()
    }

    /// The three raw measurements are drawn **alike** — thin lines — and the **averaged** power is the one
    /// heavy line, laid down last so that nothing crosses over it. That is the shape the rider asked for:
    /// the watts are no longer a special case, the average over them is.
    #[test]
    fn the_average_is_the_one_heavy_line_and_every_raw_value_is_drawn_alike() {
        let output = draw(&swinging(120));

        let heart = lines(&output, HEART);
        let cadence = lines(&output, CADENCE);
        assert_eq!(heart.len(), 1, "one heart line");
        assert_eq!(cadence.len(), 1, "one cadence line");
        let raw_width = heart[0].0;
        assert!(
            (cadence[0].0 - raw_width).abs() < 0.01,
            "the legs and the heart are drawn alike: {} against {raw_width}",
            cadence[0].0
        );

        // Two amber lines: the raw watts and the average over them.
        let power = lines(&output, POWER);
        assert_eq!(power.len(), 2, "the raw watts and their average: {power:?}");
        let alike = power
            .iter()
            .filter(|(width, _)| (*width - raw_width).abs() < 0.01)
            .count();
        assert_eq!(alike, 1, "exactly one amber line is drawn like the others");
        let heavy: Vec<f32> = power
            .iter()
            .map(|(width, _)| *width)
            .filter(|width| *width > raw_width * 1.5)
            .collect();
        assert_eq!(heavy.len(), 1, "and exactly one stands out: {heavy:?}");

        // Paint order: the legs, the heart, the raw watts — and the average last of all, on top.
        let mut order: Vec<usize> = [CADENCE, HEART]
            .into_iter()
            .map(|colour| path_indices(&output, colour)[0])
            .collect();
        order.extend(path_indices(&output, POWER));
        assert!(
            order.windows(2).all(|pair| pair[0] < pair[1]),
            "the average is the last line laid down: {order:?}"
        );
        let widths: Vec<f32> = order
            .iter()
            .map(|index| match &output.shapes[*index].shape {
                egui::Shape::Path(path) => path.stroke.width,
                other => panic!("a line is a path: {other:?}"),
            })
            .collect();
        assert_eq!(
            widths[3], heavy[0],
            "the average is the heavy one: {widths:?}"
        );
        assert_eq!(
            widths[2], raw_width,
            "the raw watts are one of the thin ones"
        );
    }

    /// A steady ride draws **flat** lines, and they sit in the middle of the plot — the floor on the window
    /// is what keeps a constant value from being drawn as its own noise at full height. Both amber lines are
    /// flat, and at the same height: the average of a constant is that constant.
    #[test]
    fn a_steady_ride_is_a_flat_line_in_the_middle() {
        let samples = steady(60, 180, 85.0, 140);
        let output = draw(&samples);
        let power = lines(&output, POWER);
        assert_eq!(power.len(), 2, "the raw watts and their average");

        // The plot runs from the legend down to the axis strip; its middle is where the lines are.
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 500.0));
        let plot_mid = (area.min.y + LEGEND_H + area.max.y - AXIS_H) / 2.0;
        for (_, points) in &power {
            let ys: Vec<f32> = points.iter().map(|p| p.y).collect();
            let (lo, hi) = (
                ys.iter().copied().fold(f32::INFINITY, f32::min),
                ys.iter().copied().fold(f32::NEG_INFINITY, f32::max),
            );
            assert!(
                (hi - lo).abs() < 0.5,
                "a constant ride draws a flat line: {lo}..{hi}"
            );
            assert!(
                (hi - plot_mid).abs() < 1.0,
                "and it stands in the plot's middle: {hi} against {plot_mid}"
            );
        }
    }

    /// A ride without a power meter has no watts line at all — a gap, never a line drawn along zero.
    #[test]
    fn an_absent_sensor_leaves_a_gap_rather_than_a_line_at_zero() {
        let samples: Vec<Sample> = (0..=60)
            .map(|s| sample(f64::from(s), None, Some(88.0), Some(150)))
            .collect();
        let output = draw(&samples);
        assert!(lines(&output, POWER).is_empty(), "no power, no amber line");
        assert_eq!(
            lines(&output, CADENCE).len(),
            1,
            "the cadence is still drawn"
        );
        assert_eq!(lines(&output, HEART).len(), 1, "and the heart");
        // The legend says so with a dash, not a zero.
        let words = texts(&output);
        assert!(
            words.iter().any(|(text, _)| text == "Power - W"),
            "the legend tells the truth about the missing watts: {words:?}"
        );
        assert!(
            words.iter().any(|(text, _)| text.starts_with("Cadence 88")),
            "and reads the cadence it has: {words:?}"
        );
        // And no band: with no watts there is no span to hold.
        assert!(
            !output
                .shapes
                .iter()
                .any(|c| matches!(&c.shape, egui::Shape::Mesh(_))),
            "no watts, no band"
        );
    }

    /// The average is an average, and the band is the span it was taken over: one one-second spike is damped
    /// into the average while the band still reaches all the way up to it, and a constant stretch leaves both
    /// at the value that was ridden.
    #[test]
    fn the_average_smooths_a_spike_and_the_band_holds_it() {
        let mut power: Vec<(f64, f64)> = (0..=60).map(|s| (f64::from(s), 200.0)).collect();
        power[30].1 = 600.0;
        let stats = window_stats(&power, 15.0);

        assert_eq!(stats.len(), power.len(), "one entry per raw sample");
        // The spike is one second inside a fifteen-second window: the band holds the whole span, the average
        // is lifted only by that one second.
        let (_, at_spike, lo, hi) = stats[30];
        assert_eq!(
            (lo, hi),
            (200.0, 600.0),
            "the band holds the whole window: {lo}..{hi}"
        );
        assert!(
            (200.0..400.0).contains(&at_spike),
            "a one-second spike is damped into the average: {at_spike}"
        );
        // Nowhere near it, nothing is left of the spike: a constant stretch averages to itself.
        assert_eq!(stats[0].1, 200.0);
        assert_eq!((stats[0].2, stats[0].3), (200.0, 200.0));
        assert_eq!(stats[60].1, 200.0);
        // And every average lies inside the span it was taken over.
        for &(t, average, lo, hi) in &stats {
            assert!(
                lo <= average && average <= hi,
                "the average at {t} s is outside its own band: {average} not in {lo}..{hi}"
            );
        }
    }

    /// The band is a **background**: painted before the gridlines and before every line, and the only filled
    /// thing in the picture — nothing is filled from the bottom any more, so the two curves it crosses stay
    /// readable.
    #[test]
    fn the_band_stands_behind_the_grid_and_nothing_is_filled_from_the_bottom() {
        let output = draw(&swinging(120));

        let meshes: Vec<usize> = output
            .shapes
            .iter()
            .enumerate()
            .filter(|(_, clipped)| matches!(&clipped.shape, egui::Shape::Mesh(_)))
            .map(|(index, _)| index)
            .collect();
        assert_eq!(
            meshes.len(),
            1,
            "the band is the only filled thing: {meshes:?}"
        );
        let band = meshes[0];
        let grid = output
            .shapes
            .iter()
            .position(|clipped| matches!(&clipped.shape, egui::Shape::LineSegment { .. }))
            .expect("the gridlines are drawn");
        assert!(
            band < grid,
            "the band is painted first: {band} against {grid}"
        );
        for colour in [POWER, HEART, CADENCE] {
            let lines = path_indices(&output, colour);
            assert!(
                !lines.is_empty() && lines.iter().all(|index| *index > band),
                "the band stands behind every line: {colour:?} {lines:?}"
            );
        }

        // A tone of its own, a step lighter than the page — a background, not a series' colour.
        let egui::Shape::Mesh(mesh) = &output.shapes[band].shape else {
            unreachable!("found as a mesh above")
        };
        assert!(
            mesh.vertices.iter().all(|vertex| vertex.color == BAND),
            "the whole band is the background tone"
        );
        assert_ne!(BAND, POWER, "the band is not the hero's colour");
    }

    /// A drawn line is a **curve through its points**, not a saw: the smoothed polyline still contains every
    /// point it was given, and it has more points than the polyline had — which is the rounding itself.
    #[test]
    fn the_curve_goes_through_every_point_it_was_given() {
        let polyline: Vec<Pos2> = (0..12)
            .map(|i| {
                let i = i as f32;
                egui::pos2(i * 20.0, 100.0 - (i * 0.7).sin() * 40.0)
            })
            .collect();
        let curve = smooth(&polyline);

        for point in &polyline {
            assert!(
                curve.iter().any(|other| (*other - *point).length() < 1e-3),
                "the curve misses {point:?}"
            );
        }
        assert!(
            curve.len() > polyline.len(),
            "rounding a corner takes more points than the corner: {} against {}",
            curve.len(),
            polyline.len()
        );
        // And it stays in the order it was given, x always growing: a line chart may not double back.
        assert!(curve.windows(2).all(|pair| pair[0].x <= pair[1].x));
    }

    /// The curve can never swing past its own data: a single sharp peak is drawn **to** the peak and no
    /// further. That is what the monotone limit is for — a plain Catmull-Rom spline overshoots here, and a
    /// watt nobody rode would then stand on the picture.
    #[test]
    fn the_curve_never_swings_past_what_was_ridden() {
        let mut polyline: Vec<Pos2> = (0..=20)
            .map(|i| egui::pos2(i as f32 * 10.0, 100.0))
            .collect();
        polyline[10].y = 20.0; // a spike: eighty pixels up, and straight back down
        let curve = smooth(&polyline);

        let top = curve
            .iter()
            .map(|point| point.y)
            .fold(f32::INFINITY, f32::min);
        let bottom = curve
            .iter()
            .map(|point| point.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert_eq!(top, 20.0, "the peak is drawn exactly at the peak");
        assert_eq!(bottom, 100.0, "and the flat parts stay flat");
    }

    /// However the corners are rounded, nothing the lines draw leaves the box the plot was given — and the
    /// lines really are curled: each has more points than the ride has samples.
    #[test]
    fn the_smoothed_lines_stay_inside_the_plot_and_are_really_curves() {
        let output = draw(&swinging(120));
        let plot = Rect::from_min_max(
            egui::pos2(PAD_X, LEGEND_H),
            egui::pos2(1000.0 - PAD_X, 500.0 - AXIS_H),
        );
        let mut seen = 0;
        for colour in [POWER, HEART, CADENCE] {
            for (_, points) in lines(&output, colour) {
                seen += points.len();
                for point in &points {
                    assert!(
                        plot.expand(0.5).contains(*point),
                        "a line at {point:?} left the plot {plot:?}"
                    );
                }
                assert!(
                    points.len() > 121,
                    "the line is smoothed, not a saw: {} points for 121 samples",
                    points.len()
                );
            }
        }
        assert!(seen > 0, "the lines are drawn at all");
    }

    /// The time axis carries the ride's own clock: it starts at the beginning and its last caption is the
    /// ride's length (or the round mark just before it).
    #[test]
    fn the_time_axis_is_the_rides_own_clock() {
        let samples = steady(600, 200, 90.0, 160);
        let output = draw(&samples);
        let captions: Vec<String> = texts(&output)
            .into_iter()
            .filter(|(_, size)| (*size - AXIS_PT).abs() < 0.5)
            .map(|(text, _)| text)
            .collect();
        assert!(
            captions.iter().any(|t| t == "0:00"),
            "the axis begins at the start: {captions:?}"
        );
        assert!(
            captions.iter().any(|t| t == "10:00"),
            "and marks the end of a ten-minute ride: {captions:?}"
        );
    }

    /// The round spans between the time gridlines are the same story the distance bar's ticks are: about
    /// six of them, and round.
    #[test]
    fn the_time_grid_steps_are_round_and_about_six_of_them() {
        assert_eq!(time_step(60.0), 15.0);
        assert_eq!(time_step(300.0), 60.0);
        assert_eq!(time_step(1_800.0), 300.0);
        // 7 200 s is the tie the search favours the *smaller* step on: 8 lines of fifteen minutes against
        // 4 of half an hour are equally far from six, and the finer grid is the one that still reads.
        assert_eq!(time_step(7_200.0), 900.0);
        for span in [120.0, 600.0, 1_800.0, 3_600.0, 7_200.0] {
            let lines = span / time_step(span);
            assert!(
                (3.0..=12.0).contains(&lines),
                "{span} s gives {lines} gridlines"
            );
        }
        assert_eq!(
            time_step(0.0),
            60.0,
            "a ride of no length still has an axis"
        );
        assert_eq!(time_step(f64::NAN), 60.0);
    }

    /// A workout ride's graph carries the **prescription**: the same amber the power is, drawn dashed, on
    /// the power's own scale — which is the whole point, because "did I hold it" is read off the two lines
    /// against each other.
    #[test]
    fn a_workout_ride_draws_the_prescription_as_a_dashed_line() {
        let samples = steady(300, 200, 88.0, 150);
        // 150 W for two minutes, then a step to 250 W for three.
        let workout = workout("0.0 150\n2.0 150\n2.0 250\n5.0 250\n");

        // The legend draws its own little amber mark in the band above the plot, so the dashes are counted
        // **inside** the plot — that is where a prescription is.
        let dashes = |output: &egui::FullOutput| -> Vec<([egui::Pos2; 2], egui::Stroke)> {
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::LineSegment { points, stroke }
                        if stroke.color == POWER && points[0].y > LEGEND_H =>
                    {
                        Some((*points, *stroke))
                    }
                    _ => None,
                })
                .collect()
        };

        let plain = draw(&samples);
        assert!(
            dashes(&plain).is_empty(),
            "no workout, no prescription — and nothing else in the picture is a segment"
        );

        let with_target = draw_with(&samples, Some(&workout));
        let drawn = dashes(&with_target);
        assert!(
            drawn.len() >= 10,
            "the prescription arrives as a run of dashes: {}",
            drawn.len()
        );

        // Two levels, because the file steps: and the ridden line stands between them, which is what one
        // scale for both buys.
        let ys: Vec<f32> = drawn
            .iter()
            .flat_map(|(points, _)| points.map(|point| point.y))
            .collect();
        let top = ys.iter().copied().fold(f32::INFINITY, f32::min);
        let bottom = ys.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            bottom - top > 5.0,
            "the step is drawn as two levels: {top}..{bottom}"
        );
        let power = lines(&with_target, POWER);
        assert_eq!(power.len(), 2, "the raw watts and their average");
        let ridden = power[0]
            .1
            .iter()
            .map(|point| point.y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(
            top < ridden && ridden < bottom,
            "the ridden line stands between the target's two levels: {ridden} in {top}..{bottom}"
        );

        // And the legend names it, with what the session asks for at the end of the ride.
        let words: Vec<String> = texts(&with_target)
            .into_iter()
            .map(|(text, _)| text)
            .collect();
        assert!(words.iter().any(|text| text == "Target 250 W"), "{words:?}");
    }

    /// A ride whose samples are compressed into few pixels — a long ride in a wide window — and whose watts
    /// swing: the band's two edges must stay **the same length**, or the wash is built from two curves that
    /// are not the same shape at all. (This is the crash a shifting test ride produced at 0:16:
    /// `index out of bounds: the len is 292 but the index is 292`.)
    #[test]
    fn the_bands_two_edges_come_out_the_same_length() {
        // Drawing it is the test: the panic lived inside `band_mesh`. How many pixels a sample spans decides
        // whether its piece is cut in two, so several window widths are drawn — the crash needed the right
        // one, and a real window is whatever size the rider's screen is.
        for width in [800.0, 1000.0, 1200.0, 1400.0, 1600.0, 1920.0] {
            let samples = jerky(292);
            let output = draw_in_window(&samples, width, 900.0);
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|clipped| matches!(clipped.shape, egui::Shape::Mesh(_))),
                "the band is on the picture at {width} px wide"
            );
        }

        // And the rule itself, on two curves of plainly different shapes: one that swings and one that is
        // flat. Rounded one after the other they end up different lengths; as a pair they cannot.
        let swinging: Vec<Pos2> = (0..300)
            .map(|i| {
                let i = i as f32;
                egui::pos2(i * 4.7, 100.0 - (i * 0.1).sin() * 40.0)
            })
            .collect();
        let flat: Vec<Pos2> = (0..300)
            .map(|i| egui::pos2(i as f32 * 4.7, 200.0))
            .collect();
        let (high, low) = smooth_pair(&swinging, &flat);
        assert_eq!(
            high.len(),
            low.len(),
            "the two edges of one band are one length"
        );
        assert!(
            high.len() > swinging.len(),
            "and the pieces are really cut: {} points for {} samples",
            high.len(),
            swinging.len()
        );
    }

    /// The legend names all three lines and shows the value each is at now.
    #[test]
    fn the_legend_names_every_line_and_its_current_value() {
        let samples = steady(90, 210, 92.0, 148);
        let output = draw(&samples);
        let words: Vec<String> = texts(&output).into_iter().map(|(t, _)| t).collect();
        for expected in ["Power 210 W", "Heart 148 bpm", "Cadence 92 rpm"] {
            assert!(
                words.iter().any(|t| t == expected),
                "{expected} is missing: {words:?}"
            );
        }
    }

    /// A ride with no samples yet (the first second, a recorder that could not open) draws the frame and
    /// invents nothing: no lines, no band, and the legend says the values are unknown.
    #[test]
    fn a_ride_with_no_samples_invents_nothing() {
        let output = draw(&[]);
        assert!(lines(&output, POWER).is_empty());
        assert!(lines(&output, HEART).is_empty());
        assert!(lines(&output, CADENCE).is_empty());
        assert!(
            !output
                .shapes
                .iter()
                .any(|c| matches!(&c.shape, egui::Shape::Mesh(_))),
            "no samples, no band"
        );
        let words: Vec<String> = texts(&output).into_iter().map(|(t, _)| t).collect();
        assert!(words.iter().any(|t| t == "Power - W"), "{words:?}");
        // The grid is still drawn, so the picture is a plot and not a blank page.
        assert!(
            output
                .shapes
                .iter()
                .any(|c| matches!(&c.shape, egui::Shape::LineSegment { .. })),
            "the gridlines are drawn"
        );
    }
}
