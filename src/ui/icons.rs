//! The pictograms of the app: **which glyph stands for what**.
//!
//! One file names every mark the app draws, so "the pictogram of a surface" has exactly one answer and
//! a new button cannot invent a second one for the same idea.
//!
//! **A font, not a drawing.** Until 2026-11-07 these were seven shapes painted into their widgets (a
//! road band, a scatter of stones, a mountain profile, a pin, a distance bar, an arcade floor, a
//! glider's triangle) — the reason being that egui's own fonts have no glyph for any of them. They were
//! replaced by Material Symbols: a TTF that egui lays out as an **atom beside the label**, because the
//! drawn set standing next to a designed one is two styles on one row, and the row that mixed them was
//! already there. The honest cost is in the README — the face is ~1.5 MB in the binary for the marks
//! the app uses, and it has no glyph for stones, a glider or an arcade floor, so those three are the
//! *nearest* glyph rather than a drawing of the thing.
//!
//! A glyph obeys the same two rules a drawing did: it is **one colour**, taken from the widget it
//! stands in (egui's own text ink — nothing here has a tone of its own), and it **fades with a disabled
//! widget** for free, because egui fades the whole painter.
//!
//! The face is registered once, on the context the window draws into ([`crate::main`]). A context
//! without it draws the codepoint as a hole — which is why the headless harnesses assert on labels.

use egui_material_icons::MaterialIcon;
use egui_material_icons::icons;

use crate::config::{SurfaceKind, View};

/// The pictogram of a **surface**.
///
/// Chosen by what the thing *is* rather than by metaphor: a made road, a scatter of loose grain, a
/// mountain profile. On the Mockingbird row the three must read apart at ~18 px — `road`, `grain` and
/// `terrain` share no silhouette (and no codepoint: the test checks it).
pub fn surface(kind: SurfaceKind) -> MaterialIcon {
    match kind {
        SurfaceKind::Street => icons::ICON_ROAD,
        SurfaceKind::Gravel => icons::ICON_GRAIN,
        SurfaceKind::Mtb => icons::ICON_TERRAIN,
    }
}

/// The pictogram of a **view**: the five ways the ride can be watched.
///
/// A pin for the map, a ruler for the distance line, a circuit for the arcade floor, a canopy for the
/// glider, a rising line for the graph. The glider's is deliberately its *activity* (paragliding) rather
/// than a bird: the view was renamed from "Bird" to "Glider", and a bird would be the old name drawn again.
pub fn view(view: View) -> MaterialIcon {
    match view {
        View::Map => icons::ICON_PIN_DROP,
        View::Line => icons::ICON_STRAIGHTEN,
        View::Arcade => icons::ICON_SPORTS_MOTORSPORTS,
        View::Glider => icons::ICON_PARAGLIDING,
        View::Graph => icons::ICON_SHOW_CHART,
    }
}

/// The ride itself: **Start ride**, and the way into a route.
pub const RIDE: MaterialIcon = icons::ICON_PLAY_ARROW;

/// A ride's **picture**: what the row's picture square draws, and the card the export folder gets.
///
/// A photograph frame rather than an arrow out of a box: the square does not hand the file to another
/// program (`upload`, `download`), it makes the picture — and the picture is also the thing the rider then
/// drags onto Strava himself.
pub const PICTURE: MaterialIcon = icons::ICON_IMAGE;

/// Waking the hardware — and letting it go again. The same mark, struck through, so a button that
/// changes its name does not change its meaning.
pub const CONNECT: MaterialIcon = icons::ICON_BLUETOOTH;
pub const DISCONNECT: MaterialIcon = icons::ICON_BLUETOOTH_DISABLED;

/// The settings page — the app's own constants, not this ride's.
pub const CONFIG: MaterialIcon = icons::ICON_TUNE;

/// Leaving the app.
pub const QUIT: MaterialIcon = icons::ICON_LOGOUT;

/// The gallery of recorded rides.
pub const HISTORY: MaterialIcon = icons::ICON_HISTORY;

/// A route from a **file** (a GPX the rider imported) — as opposed to a built-in session.
pub const ROUTE_FILE: MaterialIcon = icons::ICON_ROUTE;

/// A **built-in session**: a stretch of road the app generates, ridden for its metres.
pub const SESSION: MaterialIcon = icons::ICON_TIMER;

/// A **workout**: a prescription in watts over time, from a program of the rider's own (see [`crate::erg`]).
///
/// Material's *exercise* — a dumbbell — rather than a list or a chart: a list of numbers reads as text at
/// 18 px, and the chart is the graph view's own mark.
pub const WORKOUT: MaterialIcon = icons::ICON_FITNESS_CENTER;

/// Deleting the row the marker is on.
pub const DELETE: MaterialIcon = icons::ICON_DELETE;

/// Taking the row the marker is on as the one this ride is set up from.
pub const CHOOSE: MaterialIcon = icons::ICON_CHEVRON_RIGHT;
/// A new one — the button that starts a route, and the row that adds a stretch.
pub const ADD: MaterialIcon = icons::ICON_ADD;
/// Changing a route: the page that designs it, opened on one that exists.
pub const EDIT: MaterialIcon = icons::ICON_EDIT;
/// Putting something back where it was — the shipped routes that are missing again.
pub const RESTORE: MaterialIcon = icons::ICON_SETTINGS_BACKUP_RESTORE;

/// The way out of a screen, back to where the rider came from.
pub const BACK: MaterialIcon = icons::ICON_ARROW_BACK;

/// Writing the page's changes into the file.
pub const SAVE: MaterialIcon = icons::ICON_SAVE;

/// Importing route files through the desktop's own dialog.
pub const IMPORT: MaterialIcon = icons::ICON_FILE_OPEN;

/// The compact HUD's way back to the full ride view.
pub const FULL_VIEW: MaterialIcon = icons::ICON_FULLSCREEN;

/// Writing a finished ride out into the rider's files.
pub const EXPORT: MaterialIcon = icons::ICON_DOWNLOAD;

/// A link that is gone.
pub const LINK_OFF: MaterialIcon = icons::ICON_LINK_OFF;

/// Handing a finished ride to Strava — the mark of the button at the end of a history row.
pub const UPLOAD: MaterialIcon = icons::ICON_CLOUD_UPLOAD;

/// Handing a finished ride to Strava **without the API**: the ride's own file, shown in the file manager for
/// the rider to put on Strava's page himself. A second, distinct glyph on purpose — two squares that both
/// say "Strava" and differ only in a tooltip would be a coin toss for whoever is standing at the bike.
pub const UPLOAD_FILE: MaterialIcon = icons::ICON_UPLOAD_FILE;

/// A successful answer, where [[`crate::ui::style`]]'s tick used to be painted by hand.
pub const OK: MaterialIcon = icons::ICON_CHECK;
/// A ride that can never go to Strava: the row's upload square wears this instead of the cloud.
///
/// Its own symbol rather than the greyed cloud, because "not now" and "never" are different things: the
/// greyed cloud beside a tick means *done*, and a greyed cloud on its own would read as an upload that is
/// currently unavailable. A lock says the door is shut, which is what the sidecar's `simulated` means —
/// the numbers were never ridden, so nothing of it belongs on Strava.
pub const LOCKED: MaterialIcon = icons::ICON_LOCK;

/// A refused answer, where the painted cross used to be.
pub const FAILED: MaterialIcon = icons::ICON_CLOSE;

#[cfg(test)]
mod tests {
    use super::*;

    /// Every mark the app names, by the thing it marks — the table a swap has to be seen in.
    fn the_marks() -> Vec<(&'static str, MaterialIcon)> {
        let mut marks = vec![
            ("ride", RIDE),
            ("connect", CONNECT),
            ("disconnect", DISCONNECT),
            ("config", CONFIG),
            ("quit", QUIT),
            ("history", HISTORY),
            ("delete", DELETE),
            ("choose", CHOOSE),
            ("back", BACK),
            ("save", SAVE),
            ("import", IMPORT),
            ("full view", FULL_VIEW),
            ("link off", LINK_OFF),
            ("upload", UPLOAD),
            ("upload by hand", UPLOAD_FILE),
            ("ok", OK),
            ("failed", FAILED),
        ];
        for kind in SurfaceKind::ALL {
            marks.push((kind.as_str(), surface(kind)));
        }
        for only in View::ALL {
            marks.push((only.as_str(), view(only)));
        }
        marks
    }

    /// No two marks share a **glyph**. Checked by codepoint and not by name, and that is the whole
    /// point: 176 of the set's 3672 names are aliases of another codepoint (`terrain` and `landscape`
    /// are both `e564`), so a row built by picking two friendly-looking names can end up with the same
    /// picture twice while the code reads as if it were two.
    #[test]
    fn no_two_marks_share_a_glyph() {
        let marks = the_marks();
        for (index, (name, mark)) in marks.iter().enumerate() {
            for (other, theirs) in marks.iter().skip(index + 1) {
                assert_ne!(
                    mark.codepoint, theirs.codepoint,
                    "{name} and {other} are the same glyph ({}), only named differently",
                    mark.codepoint
                );
            }
        }
    }

    /// The seven the two rows of the home screen are built from keep the codepoints they were chosen
    /// for — a swap here is a silent look change, so it is written down (the values are the ones in
    /// `egui_material_icons` 0.8's own `.codepoints` file).
    #[test]
    fn the_two_rows_keep_their_glyphs() {
        for (mark, codepoint) in [
            (surface(SurfaceKind::Street), "\u{f472}"),
            (surface(SurfaceKind::Gravel), "\u{e3ea}"),
            (surface(SurfaceKind::Mtb), "\u{e564}"),
            (view(View::Map), "\u{e55e}"),
            (view(View::Line), "\u{e41c}"),
            (view(View::Arcade), "\u{ea2d}"),
            (view(View::Glider), "\u{e50f}"),
            (view(View::Graph), "\u{e6e1}"),
        ] {
            assert_eq!(
                mark.codepoint, codepoint,
                "the glyph of one of the seven moved: {mark:?}"
            );
        }
    }

    /// A glyph is a glyph: the codepoint is one character from the face's private area, never ordinary
    /// text (an icon that typed as `R` would be a letter in a button).
    #[test]
    fn every_mark_is_one_character_outside_plain_text() {
        for (name, mark) in the_marks() {
            let chars: Vec<char> = mark.codepoint.chars().collect();
            assert_eq!(chars.len(), 1, "{name} is not one character: {mark:?}");
            let code = chars[0] as u32;
            assert!(
                (0xE000..=0xF8FF).contains(&code),
                "{name} is not from the icon face's private area: {code:04X}"
            );
        }
    }
}
