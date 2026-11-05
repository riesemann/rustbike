//! The one place the app asks the **desktop** for something: a directory to import routes from.
//!
//! It is the desktop's dialog, not the app's: `rfd` goes through the XDG **desktop portal**
//! (`org.freedesktop.portal.FileChooser`), which on Wayland is the only way an application can offer a
//! file dialog at all — a toolkit dialog would be the app's own window, and the app has no business
//! putting a second one on screen. The portal remembers the last directory itself, which is why the app
//! now keeps no `[paths] import_dir`: with a chosen directory there is nothing left for that key to be.
//!
//! Two consequences, both of them said out loud rather than discovered:
//!
//! * the call **blocks** the caller until the rider answers — it is opened from the settings page, where
//!   nothing is riding, so nothing has to keep painting while it is up;
//! * a desktop **without** such a portal (no `xdg-desktop-portal`, or no backend for the desktop) has no
//!   dialog to offer, and the call comes back as "nothing chosen". So [`portal_available`] is asked
//!   **before** a button leads here: a button that does nothing at all is the one report this project
//!   keeps out of its UI.

use std::path::{Path, PathBuf};

/// Whether the desktop offers a file dialog at all, judged by the portal's own D-Bus service file.
///
/// It is a *service* that is asked for — the portal is a D-Bus daemon, and whether one is running cannot
/// be read off the filesystem. What this answers is the question a screen can act on: is there anything
/// here that could ever show the dialog? A desktop with the service but nothing running still comes back
/// as "nothing chosen", and that is said where the answer belongs.
pub fn portal_available() -> bool {
    [
        "/usr/share/dbus-1/services/",
        "/usr/local/share/dbus-1/services/",
    ]
    .iter()
    .map(|dir| Path::new(dir).join("org.freedesktop.portal.Desktop.service"))
    .any(|service| service.exists())
}

/// Ask the desktop for a directory, or `None` when the rider closed the dialog without choosing one.
///
/// No starting directory is passed: the portal remembers where the rider last chose, which is the only
/// memory that cannot go stale (the directory may be gone, or may have moved to another machine).
pub fn directory() -> Option<PathBuf> {
    rfd::FileDialog::new().pick_folder()
}
