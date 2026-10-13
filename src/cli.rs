//! Command-line arguments.
//!
//! Hand-rolled (no clap) to keep the dependency set small; the surface is tiny.

use std::path::PathBuf;

use anyhow::{Result, anyhow};

/// Parsed arguments.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    /// A track file to load (`.gpx`/`.tcx`).
    pub file: Option<PathBuf>,
    /// `--check`: headless summary, no window.
    pub check: bool,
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
        let mut it = args.into_iter();
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--check" => out.check = true,
                "-h" | "--help" => out.help = true,
                "-V" | "--version" => out.version = true,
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
}
