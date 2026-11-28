//! Command-line arguments.
//!
//! Hand-rolled (no clap) to keep the dependency set small; the surface is tiny.

use std::path::PathBuf;

use anyhow::{Result, anyhow};

use crate::config::{PuckMode, SurfaceKind};

/// Parsed arguments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    /// A track file to load (`.gpx`/`.tcx`).
    pub file: Option<PathBuf>,
    /// `--check`: headless summary, no window.
    pub check: bool,
    /// `--history`: list the recorded rides and exit.
    pub history: bool,
    /// `--recompute`: work every archived ride out again from its journal and exit.
    pub recompute: bool,
    /// `--mqtt`: print what would be published over MQTT and exit (no broker).
    pub mqtt: bool,
    /// `--card <RIDE>`: draw the card of an archived ride and exit. The ride may be named by its stem or by
    /// any of its three files; the picture lands in the export directory.
    pub card: Option<PathBuf>,
    /// `--probe`: run the headless BLE probe.
    pub probe: bool,
    /// `--grade <pct>`: slope the probe sends.
    pub grade: Option<f64>,
    /// `--gear <n>`: start gear for virtual shifting.
    pub gear: Option<usize>,
    /// `--seconds <n>`: probe streaming duration.
    pub seconds: Option<u64>,
    /// `--scan <n>`: how long to scan for devices, in seconds.
    pub scan: Option<u64>,
    /// `--pucks <right|left|both>`: which Click v2 shell to connect.
    pub pucks: Option<PuckMode>,
    /// `--trainer <name>`: override the trainer name match.
    pub trainer: Option<String>,
    /// `--hr <name>`: override the heart-rate name match.
    pub hr: Option<String>,
    /// `--no-hr`: do not connect a strap.
    pub no_hr: bool,
    /// Leave Bluetooth alone entirely and drive the ride synthetically, so the
    /// window can be exercised (map, profile, shifting hint) without a trainer
    /// and without getting on the bike.
    pub no_ble: bool,
    /// `--raw`: print every raw notification.
    pub raw: bool,
    /// `--replay <FILE>`: replay a JSONL of input frames on the route.
    pub replay: Option<PathBuf>,
    /// `--simulate`: synthesise a ride on the route (no hardware).
    pub simulate: bool,
    /// `--speed <KMH>`: speed for `--simulate`.
    pub speed: Option<f64>,
    /// `--difficulty <F>`: override the difficulty scale.
    pub difficulty: Option<f64>,
    /// `--surface <street|gravel|mtb>`: override the surface (and with it the ride's
    /// rolling resistance) for this run.
    pub surface: Option<SurfaceKind>,
    /// `--overlay`: start the ride in the compact HUD — a small, borderless, transparent
    /// window that can float over a video.
    pub overlay: bool,
    /// `--overlay-passthrough`: let the mouse through the HUD. The whole window, and the
    /// HUD's own way back becomes unclickable — `T` still leaves it.
    pub overlay_passthrough: bool,
    /// `--out <DIR>`: output directory for a recorded ride.
    pub out: Option<PathBuf>,
    /// `--record <FILE>`: write the probe's input frames as JSONL.
    pub record: Option<PathBuf>,
    /// `--config <path>`.
    pub config: Option<PathBuf>,
    /// `--units metric|imperial`.
    pub units: Option<String>,
    pub help: bool,
    pub version: bool,
}

impl Args {
    /// Parse the arguments (without the program name).
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Self> {
        let mut out = Args::default();
        let mut it = args.into_iter().peekable();
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--check" => out.check = true,
                "--history" => out.history = true,
                "--recompute" => out.recompute = true,
                "--mqtt" => out.mqtt = true,
                "--card" => {
                    out.card = Some(PathBuf::from(
                        it.next().ok_or_else(|| anyhow!("{arg} needs a ride"))?,
                    ));
                }
                "--probe" => out.probe = true,
                "--no-hr" => out.no_hr = true,
                "--no-ble" => out.no_ble = true,
                "--raw" => out.raw = true,
                "--pucks" => {
                    let value = it.next().ok_or_else(|| anyhow!("{arg} needs a mode"))?;
                    out.pucks = Some(PuckMode::from_name(&value).ok_or_else(|| {
                        anyhow!("--pucks expects right, left or both, got {value:?}")
                    })?);
                }
                "--simulate" => out.simulate = true,
                "--overlay" => out.overlay = true,
                "--overlay-passthrough" => {
                    out.overlay = true;
                    out.overlay_passthrough = true;
                }
                "-h" | "--help" => out.help = true,
                "-V" | "--version" => out.version = true,
                "--grade" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a percentage"))?;
                    out.grade = Some(
                        value
                            .parse()
                            .map_err(|_| anyhow!("--grade expects a number, got {value:?}"))?,
                    );
                }
                "--gear" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a gear number"))?;
                    out.gear = Some(
                        value
                            .parse()
                            .map_err(|_| anyhow!("--gear expects a number, got {value:?}"))?,
                    );
                }
                "--seconds" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a number of seconds"))?;
                    out.seconds = Some(
                        value
                            .parse()
                            .map_err(|_| anyhow!("--seconds expects a number, got {value:?}"))?,
                    );
                }
                "--scan" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a number of seconds"))?;
                    out.scan = Some(
                        value
                            .parse()
                            .map_err(|_| anyhow!("--scan expects a number, got {value:?}"))?,
                    );
                }
                "--trainer" => {
                    out.trainer = Some(it.next().ok_or_else(|| anyhow!("{arg} needs a name"))?);
                }
                "--hr" => {
                    out.hr = Some(it.next().ok_or_else(|| anyhow!("{arg} needs a name"))?);
                }
                "--replay" => {
                    out.replay = Some(PathBuf::from(
                        it.next().ok_or_else(|| anyhow!("{arg} needs a path"))?,
                    ));
                }
                "--record" => {
                    out.record = Some(PathBuf::from(
                        it.next().ok_or_else(|| anyhow!("{arg} needs a path"))?,
                    ));
                }
                "--out" => {
                    out.out = Some(PathBuf::from(
                        it.next().ok_or_else(|| anyhow!("{arg} needs a path"))?,
                    ));
                }
                "--speed" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a speed in km/h"))?;
                    out.speed = Some(
                        value
                            .parse()
                            .map_err(|_| anyhow!("--speed expects a number, got {value:?}"))?,
                    );
                }
                "--difficulty" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a scale (1.0 = original)"))?;
                    out.difficulty =
                        Some(value.parse().map_err(|_| {
                            anyhow!("--difficulty expects a number, got {value:?}")
                        })?);
                }
                "--surface" => {
                    let value = it.next().ok_or_else(|| anyhow!("{arg} needs a surface"))?;
                    out.surface = Some(SurfaceKind::from_name(&value).ok_or_else(|| {
                        anyhow!("--surface expects street, gravel or mtb, got {value:?}")
                    })?);
                }
                "-c" | "--config" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a path argument"))?;
                    out.config = Some(PathBuf::from(value));
                }
                "-u" | "--units" => {
                    let value = it
                        .next()
                        .ok_or_else(|| anyhow!("{arg} needs a value (metric or imperial)"))?;
                    out.units = Some(value);
                }
                other if other.starts_with('-') && other != "-" => {
                    return Err(anyhow!("unknown option {other} (try --help)"));
                }
                positional => {
                    if out.file.is_some() {
                        return Err(anyhow!(
                            "more than one file given (only one route is loaded)"
                        ));
                    }
                    out.file = Some(PathBuf::from(positional));
                }
            }
        }
        Ok(out)
    }
}

/// The `--help` text.
pub fn help() -> String {
    format!(
        "rustbike {}\n\
         Indoor cycling app: ride a GPX route on a smart trainer.\n\
         \n\
         USAGE:\n\
         \x20   rustbike [OPTIONS] [FILE]\n\
         \n\
         ARGS:\n\
         \x20   FILE                 a .gpx or .tcx route to load\n\
         \n\
         OPTIONS:\n\
         \x20   --check              load the route and print a headless summary\n\
         \x20   --history            list the recorded rides and exit\n\
         \x20   --recompute          write every archived ride again from its journal and exit\n\
         \x20   --mqtt               print the MQTT conversation (discovery + state) and exit\n\
         \x20   --card <RIDE>        draw the card of an archived ride (its stem or any of its files) and exit\n\
         \x20   --probe              scan and connect the trainer, send a slope, print telemetry\n\
         \x20   --grade <PCT>        slope the probe sends in percent (default 0)\n\
        \x20   --gear <N>           start gear for virtual shifting (1..24, default 12)\n\
         \x20   --seconds <N>        how long the probe streams after the slope (default 20)\n\
         \x20   --scan <N>           how long to scan for devices, in seconds (default: [ble] scan_timeout_secs)\n\
         \x20   --pucks <MODE>       Click v2 shell(s) to use: right | left | both\n\
         \x20   --trainer <NAME>     override the trainer name match\n\
         \x20   --hr <NAME>          override the heart-rate name match\n\
         \x20   --no-hr              do not connect a heart-rate strap\n\
         \x20   --no-ble             skip Bluetooth and drive the window synthetically\n\
         \x20   --raw                print every raw notification as hex\n\
         \x20   --record <FILE>      write the probe's input frames as JSONL\n\
         \x20   --replay <FILE>      replay a JSONL of input frames on FILE (the route)\n\
         \x20   --simulate           synthesise a ride on FILE (no hardware)\n\
         \x20   --speed <KMH>        speed for --simulate, and for --no-ble in the window\n\
         \x20   --difficulty <F>     override the difficulty scale (1.0 = original)\n\
         \x20   --surface <S>        street | gravel | mtb: what the ride rolls on\n\
   --overlay            start in the compact HUD (small, borderless, transparent)\n\
   --overlay-passthrough  HUD takes no mouse events; `T` is then the way back\n\
         \x20   --out <DIR>          output directory for a recorded ride\n\
         \x20   -c, --config <PATH>  configuration file (default: ~/.config/rustbike/config.toml)\n\
         \x20   -u, --units <SYS>    metric | imperial (display only; storage stays SI)\n\
         \x20   -h, --help           print this help\n\
         \x20   -V, --version        print the version\n",
        env!("CARGO_PKG_VERSION")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args> {
        Args::parse(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses_a_file_and_the_check_flag() {
        let a = parse(&["--check", "route.gpx"]).unwrap();
        assert!(a.check);
        assert_eq!(a.file, Some(PathBuf::from("route.gpx")));
    }

    /// `--recompute` is the headless sibling of `--history`: it needs the ride
    /// directory and no route, so it has to parse on its own.
    #[test]
    fn parses_the_recompute_flag_without_a_route() {
        let a = parse(&["--recompute"]).unwrap();
        assert!(a.recompute);
        assert!(!a.history);
        assert_eq!(a.file, None);
    }

    #[test]
    fn parses_valued_options() {
        let a = parse(&["-c", "cfg.toml", "--units", "imperial", "r.tcx"]).unwrap();
        assert_eq!(a.config, Some(PathBuf::from("cfg.toml")));
        assert_eq!(a.units.as_deref(), Some("imperial"));
        assert_eq!(a.file, Some(PathBuf::from("r.tcx")));
    }

    #[test]
    fn rejects_a_valued_option_without_a_value() {
        assert!(parse(&["--config"]).is_err());
        assert!(parse(&["--units"]).is_err());
    }

    #[test]
    fn rejects_unknown_options_and_double_files() {
        assert!(parse(&["--nope"]).is_err());
        assert!(parse(&["a.gpx", "b.gpx"]).is_err());
    }

    #[test]
    fn help_and_version_flags() {
        assert!(parse(&["--help"]).unwrap().help);
        assert!(parse(&["-V"]).unwrap().version);
    }

    #[test]
    fn parses_probe_options() {
        let a = parse(&[
            "--probe",
            "--grade",
            "4.5",
            "--seconds",
            "30",
            "--scan",
            "25",
            "--pucks",
            "right",
            "--trainer",
            "KICKR",
            "--no-hr",
            "--raw",
        ])
        .unwrap();
        assert!(a.probe);
        assert_eq!(a.grade, Some(4.5));
        assert_eq!(a.seconds, Some(30));
        assert_eq!(a.scan, Some(25));
        assert_eq!(a.pucks, Some(PuckMode::Right));
        assert_eq!(a.trainer.as_deref(), Some("KICKR"));
        assert!(a.no_hr);
        assert!(a.raw);
    }

    #[test]
    fn rejects_a_non_numeric_grade() {
        assert!(parse(&["--probe", "--grade", "steep"]).is_err());
    }
}
