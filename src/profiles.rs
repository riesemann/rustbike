//! The virtual routes: a folder of `.toml` files, one route each, beside the library of GPX files.
//!
//! A virtual route is a list of stretches — ride this far, at this gradient — and no place on a map, so
//! nothing about it needs a file format the app cannot read aloud. That is why there is **no index and no
//! definition in code**: `<data_dir>/virtual-routes/` *is* the list, exactly like `<data_dir>/routes/` is
//! the library. A file dropped in is a route on the next look; a file deleted is gone; a file that cannot
//! be read is a row that says why instead of silently missing.
//!
//! The sessions the app ships with are the same kind of thing: eight `.toml` files under
//! `assets/virtual-routes/`, compiled into the binary and written into the folder **on the first start
//! only**. The folder's absence is what says "first start" — a seed that re-created a missing file would
//! bring back a route the rider deleted, and an empty folder is an answer, not a gap.
//!
//! Ordering has no place in a directory, and the list's ease-first order is deliberate: a leading number in
//! the file name is what carries it (`01-flat-20-km.toml` …, sorted by file name, not by the order the
//! filesystem happens to hand out). What the row *says* is the file's own `name`, or its file name when the
//! file has none.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::config::{Config, Profile as ProfileConfig};
use crate::route::profile::ElevationProfile;
use crate::training::{Stretch, TrainingProfile};

/// The folder the virtual routes live in, under `<data_dir>` — a sibling of `routes/`.
pub const DIR: &str = "virtual-routes";

/// The only extension the folder is read for. Anything else in it is left alone (a note, an editor's
/// backup), the way the library ignores what is not a route file.
const EXTENSION: &str = "toml";

/// The routes the app ships with: file name and the file's own bytes. Written into the rider's folder on
/// the first start, and the one source of truth for "what comes with the app" — the list is not repeated
/// in code.
pub(crate) const SHIPPED: &[(&str, &str)] = &[
    (
        "01-flat-20-km.toml",
        include_str!("../assets/virtual-routes/01-flat-20-km.toml"),
    ),
    (
        "02-rolling-40-km.toml",
        include_str!("../assets/virtual-routes/02-rolling-40-km.toml"),
    ),
    (
        "03-one-climb-15-km.toml",
        include_str!("../assets/virtual-routes/03-one-climb-15-km.toml"),
    ),
    (
        "04-climb-10-km.toml",
        include_str!("../assets/virtual-routes/04-climb-10-km.toml"),
    ),
    (
        "05-intervals-3-x-2-km.toml",
        include_str!("../assets/virtual-routes/05-intervals-3-x-2-km.toml"),
    ),
    (
        "06-two-climbs-20-km.toml",
        include_str!("../assets/virtual-routes/06-two-climbs-20-km.toml"),
    ),
    (
        "07-two-climbs-10-km.toml",
        include_str!("../assets/virtual-routes/07-two-climbs-10-km.toml"),
    ),
    (
        "08-ramp-10-km.toml",
        include_str!("../assets/virtual-routes/08-ramp-10-km.toml"),
    ),
];

/// What a file the app writes starts with: two lines, the same the shipped ones carry, so a route opened in
/// an editor explains itself.
const FILE_HEADER: &str = "\
# A virtual route: stretches of gradient and no place on a map.
# km is kilometres, pct is percent of gradient.

";

/// A route's name as a file name: lower case, letters and digits kept, everything else a dash, runs of dashes
/// collapsed. An empty result is still a name a file can have.
fn slug_of(name: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash && !slug.is_empty() {
            slug.push('-');
            last_was_dash = true;
        }
    }
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "route".to_string()
    } else {
        slug.to_string()
    }
}

/// The gradient limits a route may ask for. The same bounds the shipped sessions are held to, in one
/// place: a file, an editor field and a test should not disagree about what a gradient is.
pub const GRADE_LIMIT_PCT: (f64, f64) = (-10.0, 15.0);

/// One file of the folder: a route, or the reason it is not one.
#[derive(Debug, Clone, PartialEq)]
pub struct VirtualRoute {
    pub path: PathBuf,
    /// What the list calls it: the file's `name` key, or the file's own name for a file that has none (or
    /// that could not be read at all).
    pub name: String,
    /// The route itself — `None` exactly when [`Self::error`] says why not.
    pub profile: Option<TrainingProfile>,
    /// Why the file cannot be used, in the words the row shows in red instead of numbers.
    pub error: Option<String>,
}

impl VirtualRoute {
    /// The session, when the file is one a ride could use.
    pub fn session(&self) -> Option<&TrainingProfile> {
        self.profile.as_ref()
    }
}

/// The folder, read: the routes in it, in the order their file names give.
pub struct Profiles {
    dir: PathBuf,
    routes: Vec<VirtualRoute>,
    /// A fault of the **folder** rather than of one file (it could not be created, or not be read). A
    /// broken file is a row of the list and says so there.
    problems: Vec<String>,
}

impl Profiles {
    /// Read the folder, seeding the shipped routes into it if this is the first start.
    pub fn load(config: &Config) -> Self {
        let mut book = Self {
            dir: config.data_dir().join(DIR),
            routes: Vec::new(),
            problems: Vec::new(),
        };
        book.seed();
        book.read();
        book
    }

    /// Where the routes live: the folder to drop a `.toml` into.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Read the folder again — the list is the filesystem, so a file that was written while the app was
    /// running is a route the next time the list is opened.
    pub fn reload(&mut self) {
        self.read();
    }

    /// A fault of the folder itself (it could not be created or read), for the foot of the screen. What is
    /// wrong with one *file* is in its row.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    pub fn len(&self) -> usize {
        self.routes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }

    /// The row of the list — a route, or a file that could not be read.
    pub fn get(&self, row: usize) -> Option<&VirtualRoute> {
        self.routes.get(row)
    }

    pub fn iter(&self) -> impl Iterator<Item = &VirtualRoute> {
        self.routes.iter()
    }

    /// The routes that can be ridden, which is what the route lookup and the list's own rows care about.
    pub fn sessions(&self) -> impl Iterator<Item = &TrainingProfile> {
        self.routes.iter().filter_map(VirtualRoute::session)
    }

    /// The route id of every route in the folder, paired with the route — how a ride in the history is
    /// recognised as having been ridden on one of these (a file route is recognised by its file).
    pub fn by_route_id(&self, profile: &ProfileConfig) -> Vec<(String, TrainingProfile)> {
        self.sessions()
            .map(|session| {
                let elevation =
                    ElevationProfile::from_route(&crate::training::route(session), profile);
                (crate::record::route_id(&elevation), session.clone())
            })
            .collect()
    }

    /// Write a route into the folder and read the folder again: a file the editor saved is a route the
    /// list shows the moment it is asked.
    ///
    /// `target` is the file a draft came from (an edit), or `None` for a new route — which then gets a name
    /// of its own: a number, so it sorts after the ones that were there before it, and the name made into
    /// something a file system keeps. Everything is validated first (`checked`), so a refused route leaves
    /// nothing behind.
    pub fn save(&mut self, profile: &TrainingProfile, target: Option<&Path>) -> Result<PathBuf> {
        let profile = checked(profile.clone())?;
        let path = match target {
            Some(path) => path.to_path_buf(),
            None => self.free_path(&profile.name),
        };
        let stored = Stored::from(&profile);
        let body = toml::to_string_pretty(&stored).context("writing the route as TOML")?;
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        std::fs::write(&path, format!("{FILE_HEADER}{body}"))
            .with_context(|| format!("writing {}", path.display()))?;
        self.reload();
        Ok(path)
    }

    /// The file a **new** route goes into: a number in front (so the list keeps its order), the name made
    /// into a file name, and no existing file touched.
    /// Delete a route: the file goes, the folder is read again. Deleting is the one thing this book cannot
    /// take back — the file **is** the route — so the screen that calls this asks first.
    pub fn remove(&mut self, path: &Path) -> Result<()> {
        std::fs::remove_file(path).with_context(|| format!("deleting {}", path.display()))?;
        self.reload();
        Ok(())
    }

    /// Put the shipped routes back that are **missing**, and say how many that was.
    ///
    /// Only the missing ones: a file that is there is the rider's, even when it came with the app — it may
    /// have been edited since, and this is not an update. What it is for is the one thing deleting a shipped
    /// route costs: it does not come back on its own (the folder exists, so nothing is seeded again).
    pub fn restore_shipped(&mut self) -> Result<usize> {
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        let mut written = 0;
        for (name, body) in SHIPPED {
            let path = self.dir.join(name);
            if path.exists() {
                continue;
            }
            std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
            written += 1;
        }
        self.reload();
        Ok(written)
    }

    fn free_path(&self, name: &str) -> PathBuf {
        let slug = slug_of(name);
        // After the routes that are already there: the list is ordered by these numbers, and a new route
        // belongs at the end of the rider's own, not in the middle of the shipped eight.
        let mut number = 1 + self
            .routes
            .iter()
            .filter_map(|route| {
                route
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
            })
            .filter_map(|name| name.split_once('-').map(|(head, _)| head.to_string()))
            .filter_map(|head| head.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        loop {
            let candidate = self.dir.join(format!("{number:02}-{slug}.toml"));
            if !candidate.exists() {
                return candidate;
            }
            number += 1;
        }
    }

    /// Write the shipped routes into the folder — **only while the folder itself is missing**.
    ///
    /// Deleting a route has to stay deleted, so the folder's existence is the marker and an empty folder is
    /// an answer. Failing to seed is not a reason to refuse a ride: it is said in the foot, and the rest of
    /// the app does not need these files.
    fn seed(&mut self) {
        if self.dir.exists() {
            return;
        }
        if let Err(err) = write_shipped(&self.dir) {
            self.problems
                .push(format!("{}: {err:#}", self.dir.display()));
        }
    }

    fn read(&mut self) {
        self.routes.clear();
        self.problems.clear();
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            // Only reachable when seeding failed; `seed` has already said so.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return,
            Err(err) => {
                self.problems.push(format!("{}: {err}", self.dir.display()));
                return;
            }
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
            })
            .collect();
        // By file name: the list is read, not searched, and a directory has no order of its own to keep
        // the ease-first one in — the leading number in the name does.
        files.sort_by_key(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        });
        for path in files {
            self.routes.push(read_one(&path));
        }
    }
}

/// Put the shipped files into `dir`, creating it. Used once, on the first start.
fn write_shipped(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    for (name, body) in SHIPPED {
        let path = dir.join(name);
        std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// The routes as they are shipped, parsed — the same bytes the folder is seeded with.
///
/// This is what the app's own tests ride: the sessions a rider gets on a fresh installation, read out of
/// the files that produce them rather than written down a second time. The app itself never calls it — it
/// reads the folder.
pub fn shipped() -> Vec<TrainingProfile> {
    SHIPPED
        .iter()
        .filter_map(|(name, body)| match parse(body, name) {
            Ok(profile) => Some(profile),
            Err(err) => {
                // The files ship inside the binary: a broken one is a mistake made at build time, and the
                // test that compares this list with the folder is where it shows up.
                debug_assert!(false, "the shipped route {name} does not parse: {err:#}");
                None
            }
        })
        .collect()
}

/// One file of the folder, read into a row — a route, or the reason it is not one.
fn read_one(path: &Path) -> VirtualRoute {
    let fallback = name_from_file(path);
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            return VirtualRoute {
                path: path.to_path_buf(),
                name: fallback,
                profile: None,
                error: Some(err.to_string()),
            };
        }
    };
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    match parse(&text, &fallback) {
        Ok(profile) => VirtualRoute {
            path: path.to_path_buf(),
            name: profile.name.clone(),
            profile: Some(profile),
            error: None,
        },
        Err(err) => VirtualRoute {
            path: path.to_path_buf(),
            name: fallback,
            profile: None,
            // The file's own name first: a list of rows is read down, and *which* file is wrong is the
            // thing to fix.
            error: Some(format!("{file_name}: {err:#}")),
        },
    }
}

/// Read one virtual route out of its text. `fallback` is the name the file's own name suggests, for a file
/// that carries none.
fn parse(text: &str, fallback: &str) -> Result<TrainingProfile> {
    let stored: Stored = toml::from_str(text).context("reading the route")?;
    let name = match stored.name.trim() {
        "" => fallback.to_string(),
        name => name.to_string(),
    };
    stored.into_profile(name)
}

/// The name a file suggests: its own name without the ordering prefix, with the separators turned into
/// spaces — so `09-evening-12-km.toml` is a route called `evening 12 km` if it does not name itself.
fn name_from_file(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_string())
        .unwrap_or_default();
    let without_order = match stem.split_once('-') {
        Some((head, rest)) if !head.is_empty() && head.chars().all(|c| c.is_ascii_digit()) => {
            rest.to_string()
        }
        _ => stem,
    };
    without_order.replace(['-', '_'], " ").trim().to_string()
}

/// A route as it is written down: kilometres and percent, because that is what a rider thinks in and what
/// a hand-written file should say.
#[derive(Debug, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    name: String,
    #[serde(default)]
    note: String,
    stretches: Vec<StoredStretch>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredStretch {
    km: f64,
    pct: f64,
}

impl From<&TrainingProfile> for Stored {
    fn from(profile: &TrainingProfile) -> Self {
        Self {
            name: profile.name.clone(),
            note: profile.note.clone(),
            stretches: profile
                .stretches
                .iter()
                .map(|stretch| StoredStretch {
                    km: stretch.distance_m / 1000.0,
                    pct: stretch.grade_pct,
                })
                .collect(),
        }
    }
}

impl Stored {
    fn into_profile(self, name: String) -> Result<TrainingProfile> {
        let profile = TrainingProfile {
            name,
            note: self.note.trim().to_string(),
            stretches: self
                .stretches
                .iter()
                .map(|stretch| Stretch {
                    distance_m: stretch.km * 1000.0,
                    grade_pct: stretch.pct,
                })
                .collect(),
        };
        checked(profile)
    }
}

/// What a route may be: a name, and stretches that are longer than nothing at a gradient a road could
/// have. Refused with a sentence rather than built into a route that cannot be ridden.
fn checked(profile: TrainingProfile) -> Result<TrainingProfile> {
    if profile.name.trim().is_empty() {
        bail!("a route needs a name");
    }
    if profile.stretches.is_empty() {
        bail!("{}: a route needs at least one stretch", profile.name);
    }
    for stretch in &profile.stretches {
        if !(stretch.distance_m.is_finite() && stretch.distance_m > 0.0) {
            bail!(
                "{}: a stretch of {} m is not a distance",
                profile.name,
                stretch.distance_m
            );
        }
        if !(stretch.grade_pct.is_finite()
            && (GRADE_LIMIT_PCT.0..=GRADE_LIMIT_PCT.1).contains(&stretch.grade_pct))
        {
            bail!(
                "{}: {} % is outside the {} to {} % a gradient may be here",
                profile.name,
                stretch.grade_pct,
                GRADE_LIMIT_PCT.0,
                GRADE_LIMIT_PCT.1
            );
        }
    }
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data directory of this test's own, so nothing lands in the rider's folder.
    fn config(name: &str) -> Config {
        let dir = std::env::temp_dir().join(format!("rustbike-virtual-{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary data directory");
        let mut config = Config::default();
        config.paths.data_dir = dir.display().to_string();
        config
    }

    /// A route file as a rider would write one.
    fn route_file(name: &str, stretches: &[(f64, f64)]) -> String {
        let stored = Stored {
            name: name.to_string(),
            note: String::new(),
            stretches: stretches
                .iter()
                .map(|&(km, pct)| StoredStretch { km, pct })
                .collect(),
        };
        toml::to_string(&stored).expect("a route file")
    }

    /// The first start puts the eight shipped routes into the folder, and they are the routes the app
    /// shows — read back, not remembered.
    #[test]
    fn a_first_start_writes_the_shipped_routes_into_the_folder() {
        let config = config("first-start");
        let book = Profiles::load(&config);
        assert!(book.problems().is_empty(), "{:?}", book.problems());
        assert_eq!(book.len(), SHIPPED.len());

        let files = std::fs::read_dir(book.dir())
            .expect("the folder")
            .flatten()
            .count();
        assert_eq!(files, SHIPPED.len(), "one file per route");

        // What the folder says and what the assets say are the same list — the point of seeding bytes
        // instead of writing the routes down twice.
        let from_folder: Vec<TrainingProfile> = book.sessions().cloned().collect();
        assert_eq!(from_folder, shipped());
    }

    /// The list's order is the file names' — easiest first, because the number in front of the name is what
    /// carries an order a directory does not have.
    #[test]
    fn the_order_is_the_file_names() {
        let book = Profiles::load(&config("order"));
        let names: Vec<&str> = book.iter().map(|route| route.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Flat 20 km",
                "Rolling 40 km",
                "One Climb 15 km",
                "Climb 10 km",
                "Intervals 3 x 2 km",
                "Two Climbs 20 km",
                "Two Climbs 10 km",
                "Ramp 10 km",
            ]
        );
    }

    /// Deleting a route stays deleted: the seed runs only on the first start, and an **empty** folder is an
    /// answer rather than a gap to fill.
    #[test]
    fn a_deleted_route_does_not_come_back() {
        let config = config("deleted");
        let mut book = Profiles::load(&config);
        assert_eq!(book.len(), SHIPPED.len());

        std::fs::remove_file(book.dir().join("01-flat-20-km.toml")).expect("removed");
        book.reload();
        assert_eq!(book.len(), SHIPPED.len() - 1);
        assert!(
            book.iter().all(|route| route.name != "Flat 20 km"),
            "the deleted route stayed deleted"
        );

        // And a folder that is emptied stays empty — nothing is re-seeded into it.
        let paths: Vec<PathBuf> = book.iter().map(|route| route.path.clone()).collect();
        for path in paths {
            std::fs::remove_file(path).expect("removed");
        }
        book.reload();
        assert!(book.is_empty(), "{:?}", book.iter().collect::<Vec<_>>());
        assert!(book.problems().is_empty(), "{:?}", book.problems());

        // While a folder that is gone entirely is a first start again.
        std::fs::remove_dir_all(book.dir()).expect("removed");
        let mut again = Profiles::load(&config);
        again.reload();
        assert_eq!(again.len(), SHIPPED.len());
    }

    /// A file dropped into the folder is a route on the next read — and it does not need to name itself:
    /// its file name says what it is.
    #[test]
    fn a_file_dropped_into_the_folder_is_a_route() {
        let config = config("dropped");
        let mut book = Profiles::load(&config);
        std::fs::write(
            book.dir().join("09-evening-12-km.toml"),
            route_file("", &[(3.0, 1.0), (1.0, 3.0)]),
        )
        .expect("a route file");

        book.reload();
        assert_eq!(book.len(), SHIPPED.len() + 1);
        let last = book.get(book.len() - 1).expect("the last row");
        assert_eq!(
            last.name, "evening 12 km",
            "a file without a `name` is called what its file name says"
        );
        assert!(last.error.is_none(), "{:?}", last.error);
        assert_eq!(
            last.session().map(TrainingProfile::distance_m),
            Some(4_000.0)
        );
    }

    /// A file that cannot be read, or that asks for something a road cannot do, is **a row that says why**
    /// — and it takes none of the others with it.
    #[test]
    fn a_broken_file_is_a_row_with_its_reason() {
        let config = config("broken");
        let mut book = Profiles::load(&config);
        std::fs::write(book.dir().join("09-half-a.toml"), "name = \"Half a\n").expect("written");
        std::fs::write(
            book.dir().join("10-a-wall.toml"),
            route_file("A wall", &[(1.0, 42.0)]),
        )
        .expect("written");
        // Not a `.toml`: not a route, and not an error either.
        std::fs::write(book.dir().join("notes.txt"), "hello").expect("written");

        book.reload();
        assert_eq!(
            book.len(),
            SHIPPED.len() + 2,
            "the two broken files are still rows"
        );
        assert_eq!(
            book.sessions().count(),
            SHIPPED.len(),
            "and neither of them is rideable"
        );
        let unreadable = book.get(SHIPPED.len()).expect("the first broken row");
        assert!(unreadable.session().is_none());
        assert!(
            unreadable
                .error
                .as_deref()
                .unwrap_or("")
                .contains("09-half-a.toml"),
            "the reason names the file: {:?}",
            unreadable.error
        );
        let wall = book.get(SHIPPED.len() + 1).expect("the second broken row");
        assert!(
            wall.error.as_deref().unwrap_or("").contains("42"),
            "the reason says what is wrong: {:?}",
            wall.error
        );
    }

    /// The ids a ride hangs its best time on: the eight shipped routes must keep the ids they had while they
    /// were written in code. A typo in one of the files would otherwise orphan every best time on it, and
    /// nothing in the app would say so.
    #[test]
    fn the_shipped_routes_keep_the_route_ids_rides_were_recorded_with() {
        let profile = ProfileConfig::default();
        let expected = [
            ("Flat 20 km", "26934579ddff3c37"),
            ("Rolling 40 km", "1663dba8024887b5"),
            ("One Climb 15 km", "fd2bee4f54343686"),
            ("Climb 10 km", "3dabb3d4c2795c6a"),
            ("Intervals 3 x 2 km", "1bd80e0cea1f4dc5"),
            ("Two Climbs 20 km", "080ca943eb164449"),
            ("Two Climbs 10 km", "f015546b289c56dd"),
            ("Ramp 10 km", "a227d9cade47292f"),
        ];
        for (name, id) in expected {
            let session = shipped()
                .into_iter()
                .find(|session| session.name == name)
                .unwrap_or_else(|| panic!("{name} is not shipped"));
            let elevation =
                ElevationProfile::from_route(&crate::training::route(&session), &profile);
            assert_eq!(
                crate::record::route_id(&elevation),
                id,
                "{name} changed its route id: every best time on it is now orphaned"
            );
        }
    }

    /// A route the editor saves is a file in the folder — named after the route, numbered after the ones
    /// that are there, and read back as itself by the next load.
    /// Deleting a route deletes its file — and the list is one row shorter, because the folder is the list.
    #[test]
    fn deleting_a_route_takes_its_file_away() {
        let config = config("profiles-delete");
        let mut book = Profiles::load(&config);
        let before = book.len();
        let route = book.get(0).expect("the first shipped route").clone();
        assert!(route.path.exists());

        book.remove(&route.path).expect("deleting");
        assert!(!route.path.exists(), "the file is gone");
        assert_eq!(book.len(), before - 1);
        assert!(
            book.iter().all(|other| other.path != route.path),
            "and no row points at it"
        );
        // Reading the folder again does not bring it back: deleting stays deleted.
        book.reload();
        assert_eq!(book.len(), before - 1);
    }

    /// The way back: the shipped routes that are missing are written again, and nothing that is there is
    /// touched — a route the rider edited is not an out-of-date copy.
    #[test]
    fn the_shipped_routes_can_be_put_back() {
        let config = config("profiles-restore");
        let mut book = Profiles::load(&config);
        let shipped = book.len();

        // One of the app's own, and a file of the rider's.
        let mine = book
            .save(
                &TrainingProfile {
                    name: "Evening 6 km".to_string(),
                    note: String::new(),
                    stretches: vec![Stretch {
                        distance_m: 6_000.0,
                        grade_pct: 1.0,
                    }],
                },
                None,
            )
            .expect("a route of my own");
        let edited = book.get(0).expect("a shipped route").clone();
        std::fs::write(
            &edited.path,
            "name = \"Changed by hand\"\nstretches = [{ km = 2.0, pct = 1.0 }]\n",
        )
        .expect("editing a shipped route");
        let gone = book.get(1).expect("another shipped route").clone();
        book.remove(&gone.path).expect("deleting one of the eight");

        let written = book.restore_shipped().expect("putting them back");
        assert_eq!(written, 1, "only the missing one");
        assert!(gone.path.exists(), "the deleted one is back");
        assert_eq!(
            book.len(),
            shipped + 1,
            "the rider's own route is still there, the eight are complete"
        );
        // What was there was not overwritten.
        let edited_now = book
            .iter()
            .find(|route| route.path == edited.path)
            .expect("the edited one");
        assert_eq!(
            edited_now.session().map(|profile| profile.name.as_str()),
            Some("Changed by hand")
        );
        assert!(mine.exists());
        // And a second time there is nothing to do.
        assert_eq!(book.restore_shipped().expect("again"), 0);
    }

    #[test]
    fn a_saved_route_is_a_file_in_the_folder() {
        let config = config("save-new");
        let mut book = Profiles::load(&config);
        let route = TrainingProfile {
            name: "Evening 12 km".into(),
            note: "a short one after work".into(),
            stretches: vec![
                Stretch {
                    distance_m: 3_000.0,
                    grade_pct: 1.0,
                },
                Stretch {
                    distance_m: 1_000.0,
                    grade_pct: 3.0,
                },
            ],
        };
        let path = book.save(&route, None).expect("the route was written");
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert_eq!(
            name, "09-evening-12-km.toml",
            "numbered after the shipped eight"
        );

        // The list has it, and the file reads back as the same route.
        assert_eq!(book.len(), SHIPPED.len() + 1);
        let last = book.get(book.len() - 1).expect("the last row");
        assert_eq!(last.name, "Evening 12 km");
        assert_eq!(last.session(), Some(&route));
        // And the file explains itself, like the shipped ones.
        let text = std::fs::read_to_string(&path).expect("the file");
        assert!(text.starts_with("# A virtual route"), "{text}");

        // A second route with the same name gets the next number instead of overwriting the first.
        let path = book.save(&route, None).expect("the second one");
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            "10-evening-12-km.toml"
        );
        assert_eq!(book.len(), SHIPPED.len() + 2);
    }

    /// An edit writes **the file it came from** — no second route, no renamed one.
    #[test]
    fn an_edited_route_is_written_back_into_its_own_file() {
        let config = config("save-edit");
        let mut book = Profiles::load(&config);
        let first = book.get(0).expect("the first shipped route");
        let path = first.path.clone();
        let mut edited = first.session().expect("it is a route").clone();
        edited.name = "Flat 20 km, easier".into();
        edited.stretches = vec![Stretch {
            distance_m: 20_000.0,
            grade_pct: 0.5,
        }];

        let written = book.save(&edited, Some(&path)).expect("the edit");
        assert_eq!(written, path, "the same file");
        assert_eq!(book.len(), SHIPPED.len(), "no new route appeared");
        let again = book.get(0).expect("still the first row");
        assert_eq!(again.name, "Flat 20 km, easier");
        assert_eq!(again.session().map(TrainingProfile::gain_m), Some(100.0));
    }

    /// A draft that cannot be a route is refused **before** anything is written.
    #[test]
    fn a_route_that_cannot_be_ridden_is_not_written() {
        let config = config("save-refused");
        let mut book = Profiles::load(&config);
        let before = std::fs::read_dir(book.dir()).expect("the folder").count();

        let empty = TrainingProfile {
            name: String::new(),
            note: String::new(),
            stretches: vec![Stretch {
                distance_m: 1_000.0,
                grade_pct: 1.0,
            }],
        };
        assert!(book.save(&empty, None).is_err(), "no name");
        let wall = TrainingProfile {
            name: "A wall".into(),
            note: String::new(),
            stretches: vec![Stretch {
                distance_m: 1_000.0,
                grade_pct: 42.0,
            }],
        };
        assert!(book.save(&wall, None).is_err(), "no such gradient");
        assert_eq!(
            std::fs::read_dir(book.dir()).expect("the folder").count(),
            before,
            "nothing was written"
        );
    }

    /// A name becomes a file name: lower case, dashes, nothing a file system argues about.
    #[test]
    fn a_name_becomes_a_file_name() {
        assert_eq!(slug_of("Evening 12 km"), "evening-12-km");
        assert_eq!(slug_of("Abfahrt / Tal!"), "abfahrt-tal");
        assert_eq!(slug_of("  ---  "), "route");
        assert_eq!(slug_of("Über den Berg"), "ber-den-berg");
    }

    /// A route in the folder is a route of its own: the lookup the history uses finds it, with an id
    /// nobody else has.
    #[test]
    fn a_dropped_route_is_a_route_of_its_own() {
        let config = config("route-id");
        let mut book = Profiles::load(&config);
        std::fs::write(
            book.dir().join("09-evening-12-km.toml"),
            route_file("Evening 12 km", &[(3.0, 1.0), (1.0, 3.0)]),
        )
        .expect("a route file");
        book.reload();

        let ids = book.by_route_id(&config.profile);
        assert_eq!(ids.len(), book.sessions().count());
        let (id, found) = ids.last().expect("the last one is the dropped route");
        assert_eq!(found.name, "Evening 12 km");
        assert!(!id.is_empty());
        let mut sorted: Vec<&String> = ids.iter().map(|(id, _)| id).collect();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "two routes share a route id");
    }
}
