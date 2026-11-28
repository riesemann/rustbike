//! Entry point.
//!
//! For M1 the binary is a headless tool: `--check <file>` loads a route and
//! prints its profile, climbs and distance-bin raster. The egui window is
//! added in M3.

// On Windows a GUI binary is a *console* binary unless it says otherwise, and that console window
// would sit behind the app for the whole ride. Debug builds keep it — that is where the log goes.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use eframe::egui;

use rustbike::ble::probe::ProbeOptions;
use rustbike::cli::Args;
use rustbike::compare;
use rustbike::config::Config;
use rustbike::history;
use rustbike::record;
use rustbike::ride::InputFrame;
use rustbike::route::Route;
use rustbike::route::bins::DistanceBins;
use rustbike::route::climb::ClimbList;
use rustbike::route::load;
use rustbike::route::profile::ElevationProfile;
use rustbike::units::Units;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let args = Args::parse(std::env::args().skip(1))?;

    if args.help {
        print!("{}", rustbike::cli::help());
        return Ok(());
    }
    if args.version {
        println!("rustbike {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let config_path = args.config.clone().unwrap_or_else(Config::default_path);
    if args.config.is_none() {
        // First start: leave the commented template behind, so there is a file to edit
        // (weight, surface, paths) instead of one to write from scratch. A `-c` path the
        // user pointed at is theirs — read, but not created behind their back.
        Config::ensure_file(&config_path)?;
    }
    let config = Config::load(&config_path)?;

    // `--history` needs no route: the ride directory is the index.
    if args.history {
        let units = args
            .units
            .as_deref()
            .map(Units::from_name)
            .unwrap_or_else(|| Units::from_name(&config.ui.units));
        return print_history(&config, units);
    }

    // `--recompute` works the archive out again from the journals. The journal is the
    // ride and the two files next to it are derived from it, so a change in how they
    // are derived can be applied to the rides already on disk — the paused samples
    // that used to be averaged in, say. A file that already says the right thing is
    // left alone, timestamp included.
    if args.recompute {
        return recompute_rides(&config);
    }

    // `--mqtt` needs no route either: it prints the conversation the app would have
    // with a broker — every discovery message and two example states — and exits.
    if args.mqtt {
        print!("{}", rustbike::mqtt::dry_run(&config));
        return Ok(());
    }

    // `--card RIDE` draws the picture of an archived ride. It needs no window: the
    // same renderer the app uses when an upload finishes writes the file here, so a
    // rider can look at the card — and look it over — before anything is uploaded.
    if let Some(ride) = &args.card {
        let path = rustbike::card::write_for(&config, ride)?;
        println!("{}", path.display());
        return Ok(());
    }

    // The window's flags, resolved once: `--no-ble` drives the ride synthetically, so
    // the window can be exercised without a trainer and without getting on the bike.
    // `--no-ble` alone still needs *a* speed to be driven by, so the default stands in for it; whether the
    // rider named one is a separate flag, and that is the one the ride is driven *at* (`--speed`).
    let sim_speed_kmh = args.no_ble.then(|| args.speed.unwrap_or(25.0));
    let pinned_speed = args.no_ble && args.speed.is_some();
    let gui_options = |route: Option<PathBuf>| rustbike::app::Options {
        difficulty: args.difficulty,
        surface: args.surface,
        sim_speed_kmh,
        pinned_speed,
        scan_seconds: args.scan,
        route,
        config_path: config_path.clone(),
        overlay: args.overlay,
        overlay_passthrough: args.overlay_passthrough.then_some(true),
    };

    let Some(file) = args.file.clone() else {
        if args.probe {
            let opts = ProbeOptions {
                grade_pct: args.grade.unwrap_or(0.0),
                difficulty: args.difficulty,
                gear: args.gear,
                seconds: args.seconds.unwrap_or(20),
                scan_seconds: args.scan,
                pucks: args.pucks,
                connect_hr: !args.no_hr,
                trainer_match: args.trainer.clone(),
                hr_match: args.hr.clone(),
                raw: args.raw,
                record: args.record.clone(),
            };
            let runtime = tokio::runtime::Runtime::new().context("building the tokio runtime")?;
            return runtime.block_on(rustbike::ble::probe::run(&config, opts));
        }
        // These read a route and nothing else; say so rather than opening a window on
        // nothing. (`--help` is what the shell wants, not a screen with no route.)
        if args.check || args.simulate || args.replay.is_some() {
            anyhow::bail!("--check, --simulate and --replay need a route file");
        }
        // No route given: the window opens on the start screen, where one is picked.
        return run_gui(config, gui_options(None));
    };

    let units = args
        .units
        .as_deref()
        .map(Units::from_name)
        .unwrap_or_else(|| Units::from_name(&config.ui.units));

    let route = load::load(&file).with_context(|| format!("loading {}", file.display()))?;
    let profile = ElevationProfile::from_route(&route, &config.profile);
    // What this ride is scaled with: the surface's rolling resistance and the
    // difficulty, with the command line's overrides on top of the config's.
    let kind = args.surface.unwrap_or(config.surface.kind);
    let difficulty = args.difficulty.unwrap_or(config.difficulty.scale);
    let resistance = config.surface.resistance(kind, difficulty);

    if args.replay.is_some() || args.simulate {
        return run_recording(&config, &args, &route, profile, resistance, units);
    }

    if args.check {
        let climbs = ClimbList::from_profile(&profile, &config.profile);
        let bins = DistanceBins::new(profile.total_distance_m, config.profile.bin_size_m);
        print_summary(&file, &route, &profile, &climbs, &bins, units);
        return Ok(());
    }

    // A route on the command line: into the ride with it, no start screen.
    run_gui(config, gui_options(Some(file)))
}

/// Open the eframe window — on a route given on the command line, or on the start
/// screen where one is chosen.
fn run_gui(config: Config, options: rustbike::app::Options) -> Result<()> {
    // The journals of rides that were never saved belong to no ride and are offered nowhere, so they
    // are tidied up here — once, at start-up, before the window is even built. A ride that is running
    // right now has a journal seconds old and is therefore never a candidate (see
    // [`rustbike::history::prune_orphan_journals`]); `[record] keep_orphan_journals_days = 0` keeps
    // them all. A directory that cannot be tidied is said and then ignored: it is not worth a window
    // that refuses to open.
    let rides_dir = config.data_dir().join("rides");
    match rustbike::history::prune_orphan_journals(
        &rides_dir,
        config.record.keep_orphan_journals_days,
    ) {
        Ok(pruned) if !pruned.is_empty() => println!(
            "removed {} journal(s) of rides that were not saved ({:.1} MB) - kept for {} day(s), see [record] keep_orphan_journals_days",
            pruned.removed.len(),
            pruned.bytes as f64 / 1_048_576.0,
            config.record.keep_orphan_journals_days
        ),
        Ok(_) => {}
        Err(err) => eprintln!("warning: cannot tidy {}: {err:#}", rides_dir.display()),
    }

    // The window is created transparency-capable either way: on Wayland a surface's alpha
    // mode is decided when the surface is made, not later, so the compact HUD (which is
    // transparent) has to be planned for at creation. In the full view the app paints an
    // opaque background, so nothing looks different.
    //
    // Only a *route on the command line* opens in the HUD: with `--overlay` and no route
    // the start screen is what is up, and a small transparent window is the wrong shape
    // for picking a route.
    let overlay = options.overlay && options.route.is_some();
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_transparent(true)
            .with_inner_size(if overlay {
                [
                    config.ui.overlay_width.max(rustbike::ui::overlay::MIN_W),
                    config.ui.overlay_height.max(rustbike::ui::overlay::MIN_H),
                ]
            } else {
                [1920.0, 1080.0]
            })
            .with_min_inner_size(if overlay {
                [rustbike::ui::overlay::MIN_W, rustbike::ui::overlay::MIN_H]
            } else {
                [rustbike::app::MIN_WINDOW.x, rustbike::app::MIN_WINDOW.y]
            })
            .with_decorations(!overlay)
            .with_window_level(if overlay {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            })
            .with_title(if overlay {
                "rustbike overlay"
            } else {
                "rustbike"
            }),
        ..Default::default()
    };
    eframe::run_native(
        "rustbike",
        native,
        Box::new(move |cc| {
            // The app's palette is dark all the way down (see `ui::style`), and the one thing the
            // style does not reach is the window's own background: the pages paint it from
            // `ui.visuals().panel_fill`, which egui takes from the *system* theme. On a Mac set to
            // light mode that is white, and the dark navy controls sit on a white page — reported
            // from the first Mac run. So the theme is pinned to dark instead of following the OS.
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            // The buttons' and the choice rows' pictograms are glyphs of this face, and it has to be in
            // the atlas before the first frame — a call during a frame is too late (see
            // [`rustbike::ui::style::register_icon_face`]).
            rustbike::ui::style::register_icon_face(&cc.egui_ctx);
            Ok(Box::new(rustbike::app::Root::new(config, options)))
        }),
    )
    .map_err(|err| anyhow::anyhow!("failed to start the window: {err}"))
}

/// Record a ride headless — either from a recorded JSONL or from a synthetic
/// constant-speed ride — and write the TCX plus sidecar.
fn run_recording(
    config: &Config,
    args: &Args,
    route: &Route,
    profile: ElevationProfile,
    resistance: rustbike::ride::Resistance,
    units: Units,
) -> Result<()> {
    let frames = match &args.replay {
        Some(path) => read_frames(path)?,
        None => record::simulate_frames(&profile, args.speed.unwrap_or(25.0)),
    };
    if frames.is_empty() {
        anyhow::bail!("no input frames to replay");
    }
    let out_dir = args
        .out
        .clone()
        .unwrap_or_else(|| config.data_dir().join("rides"));
    let finished = record::replay(
        profile,
        &config.ride,
        resistance,
        rustbike::ride::Physics {
            mass_kg: config.rider.weight_kg + config.rider.bike_weight_kg,
            cda_m2: config.rider.cda_m2,
            max_descent_kmh: config.rider.max_descent_kmh,
        },
        config.record.record_gps,
        config.profile.bin_size_m,
        route.name.clone(),
        now_unix(),
        &frames,
        &out_dir,
        // `--simulate` invented these frames (`--speed` is a flag, the heart rate the demo's own); a
        // `--replay` re-runs the rider's **recorded** inputs, which is not the same thing at all — so only
        // the first is marked, and only that one locks its ride out of Strava (`RideMeta::simulated`).
        args.simulate,
    )?;

    println!("recorded ride ({} input frames)", frames.len());
    println!("  tcx:     {}", finished.tcx.display());
    println!("  sidecar: {}", finished.sidecar.display());
    println!("  journal: {}", finished.journal.display());
    println!(
        "  {} · moving {} · route_id {}",
        units.format_distance(finished.meta.distance_m),
        Units::format_duration(finished.meta.duration_s),
        finished.meta.route_id,
    );
    Ok(())
}

/// List the recorded rides — the same list the window shows with `h`, for the
/// shell. Every ride writes a sidecar next to its TCX, so this reads the ride
/// directory and needs no route file.
fn print_history(config: &Config, units: Units) -> Result<()> {
    let dir = config.data_dir().join("rides");
    let history = history::list_rides(&dir)?;
    if history.rides.is_empty() {
        println!("no rides in {}", dir.display());
        return Ok(());
    }
    let offset = history::local_offset();
    let bests = compare::fastest_per_route(&history.rides);
    println!(
        "{} ride(s) in {} - {} in total",
        history.rides.len(),
        dir.display(),
        units.format_distance(history.total_distance_m())
    );
    for ride in &history.rides {
        let meta = &ride.meta;
        let summary = &meta.summary;
        let mut line = format!(
            "  {}  {}  {}  {}",
            history::format_started(meta.started_at_unix, offset),
            meta.route_name.as_deref().unwrap_or("(unnamed route)"),
            units.format_distance(meta.distance_m),
            Units::format_duration(meta.duration_s)
        );
        if let Some(avg) = summary.avg_power_w {
            line.push_str(&format!("  avg {avg:.0} W"));
        }
        if let Some(max) = summary.max_power_w {
            line.push_str(&format!("  max {max} W"));
        }
        if let Some(avg) = summary.avg_heart_rate_bpm {
            line.push_str(&format!("  avg {avg:.0} bpm"));
        }
        if summary.ascent_m > 0.5 {
            line.push_str(&format!(
                "  {} up",
                units.format_elevation(summary.ascent_m)
            ));
        }
        // Where it stands against the best of its route; a ride that stopped early
        // gets nothing, because a shorter ride is not a faster one.
        if let Some(reference) = bests.get(&meta.route_id) {
            match compare::standing(ride, reference) {
                Some(compare::Standing::Best) => line.push_str("  best"),
                Some(compare::Standing::Gap(delta)) => {
                    line.push_str(&format!("  {}", Units::format_delta(delta)));
                }
                None => {}
            }
        }
        println!("{line}");
    }
    for broken in &history.unreadable {
        println!("  unreadable: {broken}");
    }
    Ok(())
}

/// Re-derive every ride in the archive from its journal, and say what changed.
///
/// The counterpart of [`print_history`]: that one reads the sidecars, this one works
/// them out again from the samples and writes back what no longer agrees — which is
/// the only way a ride that was already written can be brought up to date when the
/// way it is written changes. One bad ride does not stop the others: it is reported
/// and the run carries on, because an archive of fifteen good rides is not worth
/// losing to a sixteenth that cannot be read.
fn recompute_rides(config: &Config) -> Result<()> {
    let dir = config.data_dir().join("rides");
    let history = history::list_rides(&dir)?;
    if history.rides.is_empty() {
        println!("no rides in {}", dir.display());
        return Ok(());
    }
    println!("{} ride(s) in {}", history.rides.len(), dir.display());
    let mut rewritten = 0;
    for ride in &history.rides {
        let stem = ride
            .journal
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("<ride>");
        match record::rewrite_from_journal(&ride.journal, &ride.meta) {
            Ok(done) if done.changed() => {
                rewritten += 1;
                println!("  {stem}  {}", recompute_diff(&done));
            }
            Ok(_) => {}
            Err(err) => println!("  {stem}  left as it is: {err:#}"),
        }
    }
    if rewritten == history.rides.len() {
        println!("all {} ride(s) written again", history.rides.len());
    } else {
        println!(
            "{rewritten} of {} ride(s) written again; the rest already agreed with their journals",
            history.rides.len()
        );
    }
    for broken in &history.unreadable {
        println!("  unreadable: {broken}");
    }
    Ok(())
}

/// The one line under a ride `--recompute` rewrote: the numbers that moved, and
/// nothing else. A ride whose file was rewritten without a number changing (a
/// timestamp axis, say) says so rather than printing an empty line.
fn recompute_diff(done: &record::Rewritten) -> String {
    let (before, after) = (&done.before, &done.meta.summary);
    let mut parts = Vec::new();
    match (before.avg_power_w, after.avg_power_w) {
        (Some(old), Some(new)) if (old - new).abs() >= 0.05 => {
            parts.push(format!("avg {old:.0} -> {new:.0} W"))
        }
        (None, Some(new)) => parts.push(format!("avg -> {new:.0} W")),
        _ => {}
    }
    match (before.avg_heart_rate_bpm, after.avg_heart_rate_bpm) {
        (Some(old), Some(new)) if (old - new).abs() >= 0.05 => {
            parts.push(format!("avg {old:.0} -> {new:.0} bpm"))
        }
        (None, Some(new)) => parts.push(format!("avg -> {new:.0} bpm")),
        _ => {}
    }
    if before.samples != after.samples {
        parts.push(format!("{} -> {} samples", before.samples, after.samples));
    }
    if parts.is_empty() {
        parts.push("the file, not the numbers".to_string());
    }
    parts.join(", ")
}

/// Read a JSONL of input frames (one `InputFrame` per line).
fn read_frames(path: &std::path::Path) -> Result<Vec<InputFrame>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read frames {}", path.display()))?;
    let mut frames = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        frames.push(
            serde_json::from_str(line)
                .with_context(|| format!("line {} of {}", index + 1, path.display()))?,
        );
    }
    Ok(frames)
}

fn now_unix() -> f64 {
    time::OffsetDateTime::now_utc().unix_timestamp() as f64
}

fn print_summary(
    file: &std::path::Path,
    route: &Route,
    profile: &ElevationProfile,
    climbs: &ClimbList,
    bins: &DistanceBins,
    units: Units,
) {
    let name = route.name.as_deref().unwrap_or("(unnamed)");
    println!("route:   {name}  ({})", file.display());
    println!(
        "         {} points, {} segment(s), {}",
        route.point_count(),
        route.segments.len(),
        units.format_distance(route.length_m())
    );

    if profile.is_empty() {
        println!("profile: no elevation data");
        return;
    }

    let min = profile.min_elevation_m.unwrap_or(0.0);
    let max = profile.max_elevation_m.unwrap_or(0.0);
    println!(
        "profile: {} … {}  (+{} / -{}), steepest {:.1} %",
        units.format_elevation(min),
        units.format_elevation(max),
        units.format_elevation(profile.ascent_m),
        units.format_elevation(profile.descent_m),
        profile.max_gradient_pct,
    );
    println!(
        "timed:   {}",
        if profile.timed {
            "yes (ride pace comes from the file's timestamps)"
        } else {
            "no (a cruise speed would be assumed)"
        }
    );

    if climbs.is_empty() {
        println!("climbs:  none");
    } else {
        println!("climbs:  {}", climbs.climbs.len());
        for (i, c) in climbs.climbs.iter().enumerate() {
            println!(
                "  {:>2}. {:>7} → {:>7}  {} gained, {:.1} % avg, {:.0} m long",
                i + 1,
                units.format_distance(c.start_m),
                units.format_distance(c.summit_m),
                units.format_elevation(c.gain_m),
                c.avg_gradient_pct,
                c.length_m,
            );
        }
    }

    println!(
        "bins:    {} × {} m (comparison raster)",
        bins.count, bins.bin_size_m as u64
    );
}
