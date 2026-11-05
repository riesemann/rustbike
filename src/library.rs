//! The route library: the files the start screen offers, and the way new ones
//! get in.
//!
//! The library is a directory (`<data_dir>/routes`) of route files, nothing else —
//! no index, no database. Two reasons: the ride history works the same way (the
//! sidecars *are* the index), and a file the user drops in by hand has to show up
//! without a second step.
//!
//! **Import** copies from a directory the rider picks in the desktop's own dialog
//! ([`crate::pick`]) instead of from a path in the config: the files stay where the
//! rider keeps them, and the library keeps its own copy, so editing or deleting
//! the original cannot break a route the archive refers to.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::config::Profile as ProfileConfig;
use crate::route::climb::ClimbList;
use crate::route::load;
use crate::route::profile::ElevationProfile;

/// What the start screen shows for one route file.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteFile {
    pub path: PathBuf,
    /// The route's own name, or the file stem when the file has none.
    pub name: String,
    /// The route's length, `None` when the file could not be read.
    pub distance_m: Option<f64>,
    pub ascent_m: Option<f64>,
    pub climbs: usize,
    /// How long the file's own clock says the route takes, in seconds — `None` when the file carries no
    /// timestamps, which is most planned (not recorded) routes. A route recorded on a ride carries that
    /// ride's time; a drawn one does not, and a made-up number would be worse than none.
    pub duration_s: Option<f64>,
    /// The timestamp of the route's first point, in seconds since the Unix epoch — the day it was recorded.
    pub started_at: Option<f64>,
    pub modified: Option<SystemTime>,
    /// Why the file could not be used — shown in red instead of the numbers, because
    /// a route that silently does not appear is worse than one that says why.
    pub error: Option<String>,
}

impl RouteFile {
    /// The route's own name, falling back to the file's.
    fn from_path(path: &Path, config: &ProfileConfig) -> Self {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "(unnamed)".into());
        let modified = std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok();
        let mut entry = Self {
            path: path.to_path_buf(),
            name: stem,
            distance_m: None,
            ascent_m: None,
            climbs: 0,
            duration_s: None,
            started_at: None,
            modified,
            error: None,
        };
        // Parsed here rather than on selection: the list is what the rider picks
        // from, and "17.8 km, 2 climbs" is the difference between two files. The
        // files are small and there are a handful of them.
        match load::load(path) {
            Ok(route) => {
                if let Some(name) = route.name.clone()
                    && !name.trim().is_empty()
                {
                    entry.name = name;
                }
                let profile = ElevationProfile::from_route(&route, config);
                if !profile.is_empty() {
                    entry.distance_m = Some(profile.total_distance_m);
                    entry.ascent_m = Some(profile.ascent_m);
                    entry.climbs = ClimbList::from_profile(&profile, config).climbs.len();
                    // The file's own clock, where it has one. `timed` is the profile's own verdict on
                    // whether every sample carries a time, so the duration is the time the file was ridden
                    // in and not a guess stitched together from some of its timestamps.
                    if profile.timed {
                        entry.duration_s =
                            profile.samples.last().and_then(|sample| sample.elapsed_s);
                        entry.started_at = route.points().find_map(|point| point.time);
                    }
                }
            }
            Err(err) => entry.error = Some(format!("{err:#}")),
        }
        entry
    }

    pub fn is_usable(&self) -> bool {
        self.error.is_none()
    }
}

/// What one `i` press did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImportSummary {
    /// File names copied into the library.
    pub copied: Vec<String>,
    /// File names already in it (or not a route at all).
    pub skipped: Vec<String>,
    /// Why nothing could be imported at all (no directory, unreadable).
    pub error: Option<String>,
}

impl ImportSummary {
    /// One line for the screen and the terminal log.
    pub fn describe(&self, import_dir: &Path) -> String {
        if let Some(error) = &self.error {
            return format!("import: {error}");
        }
        if self.copied.is_empty() {
            if self.skipped.is_empty() {
                return format!("nothing to import from {}", import_dir.display());
            }
            return format!(
                "no new routes in {} ({} already here)",
                import_dir.display(),
                self.skipped.len()
            );
        }
        format!(
            "imported {} route(s): {}{}",
            self.copied.len(),
            self.copied.join(", "),
            if self.skipped.is_empty() {
                String::new()
            } else {
                format!(" ({} already here)", self.skipped.len())
            }
        )
    }
}

/// The route files in one directory.
#[derive(Debug, Clone, PartialEq)]
pub struct Library {
    pub dir: PathBuf,
    pub routes: Vec<RouteFile>,
}

impl Library {
    /// Read the library directory. A missing directory is not an error — a fresh
    /// install has none, and the start screen says so.
    pub fn load(dir: &Path, config: &ProfileConfig) -> Self {
        let mut routes = Vec::new();
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file() || !is_route_file(&path) {
                    continue;
                }
                routes.push(RouteFile::from_path(&path, config));
            }
        }
        // By name: the list is read, not searched.
        routes.sort_by_key(|route| route.name.to_lowercase());
        Self {
            dir: dir.to_path_buf(),
            routes,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }

    /// The index of the route that should be selected when the screen opens: the
    /// first usable one.
    pub fn first_usable(&self) -> Option<usize> {
        self.routes.iter().position(RouteFile::is_usable)
    }

    /// Copy every route file of `import_dir` that the library does not have yet, then
    /// re-read the library.
    ///
    /// Skipped are files that are already there (by name — the user's file wins, we
    /// never overwrite) and files that are not routes. Subdirectories are not walked:
    /// the import directory is a shelf, not a tree, and copying somebody's whole
    /// archive by accident is not a favour.
    pub fn import(&mut self, import_dir: &Path, config: &ProfileConfig) -> ImportSummary {
        let mut summary = ImportSummary::default();
        let entries = match std::fs::read_dir(import_dir) {
            Ok(entries) => entries,
            Err(err) => {
                summary.error = Some(format!("{} cannot be read ({err})", import_dir.display()));
                return summary;
            }
        };

        let mut copied_any = false;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() || !is_route_file(&path) {
                continue;
            }
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().to_string()) else {
                continue;
            };
            let target = self.dir.join(&name);
            if target.exists() {
                summary.skipped.push(name);
                continue;
            }
            if let Err(err) =
                std::fs::create_dir_all(&self.dir).and_then(|_| std::fs::copy(&path, &target))
            {
                summary.error = Some(format!("copying {name} failed ({err})"));
                continue;
            }
            summary.copied.push(name);
            copied_any = true;
        }

        if copied_any {
            // New files on the shelf: re-read instead of patching the list, so the
            // numbers come from the same code as the first read.
            *self = Self::load(&self.dir.clone(), config);
        }
        summary.copied.sort();
        summary.skipped.sort();
        summary
    }
}

/// Whether a path looks like a route file the app can load.
fn is_route_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .as_deref(),
        Some("gpx") | Some("tcx")
    )
}

/// How many route files a library directory holds.
///
/// Counted rather than read: a settings page wants to say "47 routes", and
/// [`Library::load`] parses every file to say what each one *is*. A missing directory is zero — a fresh
/// installation has no library yet. Directories and files that are not routes are not counted, exactly as
/// [`Library::load`] leaves them out, so the two cannot disagree about what "the library" is.
pub fn count_routes(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| entry.path().is_file() && is_route_file(&entry.path()))
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpx(name: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">
 <trk><name>{name}</name><trkseg>
  <trkpt lat="48.0000" lon="11.0000"><ele>500</ele></trkpt>
  <trkpt lat="48.0100" lon="11.0000"><ele>560</ele></trkpt>
  <trkpt lat="48.0200" lon="11.0000"><ele>520</ele></trkpt>
 </trkseg></trk>
</gpx>"#
        )
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustbike-library-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        dir
    }

    /// The library reads what is in its directory and nothing else, and a file that
    /// cannot be parsed says so instead of disappearing.
    #[test]
    fn the_library_lists_the_route_files_of_its_directory() {
        let dir = scratch("list");
        std::fs::write(dir.join("alps.gpx"), gpx("Alpine Pass")).unwrap();
        std::fs::write(dir.join("notes.txt"), "not a route").unwrap();
        std::fs::write(dir.join("broken.gpx"), "<gpx><trk>").unwrap();

        let library = Library::load(&dir, &ProfileConfig::default());
        assert_eq!(library.routes.len(), 2, "the .txt is not a route");
        assert_eq!(library.routes[0].name, "Alpine Pass");
        assert!(library.routes[0].is_usable());
        assert!(library.routes[0].distance_m.unwrap() > 2000.0);
        assert_eq!(library.routes[1].name, "broken");
        assert!(!library.routes[1].is_usable(), "it must say why it is out");
        // The one that cannot be used is not the one the screen opens on.
        assert_eq!(library.first_usable(), Some(0));
    }

    /// Import copies what is new, never overwrites what is there, ignores everything
    /// that is not a route, and re-reads the library so the new entries are complete.
    #[test]
    fn import_copies_the_new_files_and_leaves_the_rest_alone() {
        let shelf = scratch("import-shelf");
        let library_dir = scratch("import-library");
        std::fs::write(shelf.join("one.gpx"), gpx("One")).unwrap();
        std::fs::write(shelf.join("two.gpx"), gpx("Two")).unwrap();
        std::fs::write(shelf.join("notes.md"), "not a route").unwrap();
        std::fs::write(library_dir.join("one.gpx"), gpx("One (mine, edited)")).unwrap();

        let config = ProfileConfig::default();
        let mut library = Library::load(&library_dir, &config);
        let summary = library.import(&shelf, &config);

        assert_eq!(summary.copied, vec!["two.gpx".to_string()]);
        assert_eq!(summary.skipped, vec!["one.gpx".to_string()]);
        assert!(summary.error.is_none());

        // The library now holds both, and the one that was already there is untouched.
        assert_eq!(library.routes.len(), 2);
        let mine = library
            .routes
            .iter()
            .find(|route| route.path.ends_with("one.gpx"))
            .expect("still there");
        assert_eq!(mine.name, "One (mine, edited)");

        // Importing again changes nothing.
        let again = library.import(&shelf, &config);
        assert!(again.copied.is_empty());
        assert_eq!(again.skipped.len(), 2);

        // A directory that is not there is reported, not a panic.
        let missing = library.import(&shelf.join("nope"), &config);
        assert!(missing.error.is_some());
        assert!(missing.describe(&shelf.join("nope")).starts_with("import:"));
    }

    /// An empty library is a normal state, not a failure.
    #[test]
    fn a_library_without_a_directory_is_simply_empty() {
        let dir = scratch("empty").join("does-not-exist");
        let library = Library::load(&dir, &ProfileConfig::default());
        assert!(library.is_empty());
        assert_eq!(library.first_usable(), None);
    }
}
