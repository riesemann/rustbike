//! Entry point.
//!
//! For M1 the binary is a headless tool: `--check <file>` loads a route and
//! prints its profile, climbs and distance-bin raster. The egui window is
//! added in M3.

use std::process::ExitCode;

use anyhow::{Context, Result};

use rustbike::ble::probe::ProbeOptions;
use rustbike::cli::Args;
use rustbike::config::Config;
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

    let config = match &args.config {
        Some(path) => Config::load(path)?,
        None => Config::load(&Config::default_path())?,
    };

    let Some(file) = args.file else {
        if args.probe {
            let opts = ProbeOptions {
                grade_pct: args.grade.unwrap_or(0.0),
                seconds: args.seconds.unwrap_or(20),
                connect_hr: !args.no_hr,
                trainer_match: args.trainer.clone(),
                hr_match: args.hr.clone(),
                raw: args.raw,
            };
            let runtime = tokio::runtime::Runtime::new().context("building the tokio runtime")?;
            return runtime.block_on(rustbike::ble::probe::run(&config, opts));
        }
        // No route and no window yet: show the help.
        print!("{}", rustbike::cli::help());
        return Ok(());
    };

    let units = args
        .units
        .as_deref()
        .map(Units::from_name)
        .unwrap_or_else(|| Units::from_name(&config.ui.units));

    let route = load::load(&file).with_context(|| format!("loading {}", file.display()))?;
    let profile = ElevationProfile::from_route(&route, &config.profile);
    let climbs = ClimbList::from_profile(&profile, &config.profile);
    let bins = DistanceBins::new(profile.total_distance_m, config.profile.bin_size_m);

    print_summary(&file, &route, &profile, &climbs, &bins, units);
    Ok(())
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
