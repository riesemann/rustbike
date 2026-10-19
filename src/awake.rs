//! Holding the desktop's own idle timer off while a ride is running.
//!
//! The window cannot do this. Screen blanking (and on a laptop, suspending) is
//! decided by the desktop, not by egui: on KDE the screen went black in the
//! middle of a ride, and getting it back means touching the keyboard — that is,
//! getting off the bike. The fix is an OS-level request (Linux: D-Bus
//! `org.freedesktop.ScreenSaver.Inhibit` plus a logind inhibitor; macOS:
//! `IOPMAssertion`; Windows: `SetThreadExecutionState`), and `keepawake` covers
//! all three from one API.
//!
//! The guard is tied to the *ride*, not to the process: taken when the ride
//! starts, given up when it ends, so sitting on the start screen does not keep a
//! laptop awake. The request carries a reason and the app name, so the desktop's
//! inhibitor list names rustbike instead of an unknown client.
//!
//! `keepawake`'s Linux backend is blocking zbus. The call happens once per state
//! change, never per frame, so it costs one round trip at the start and one at
//! the end of a ride.

use crate::ride::RideState;

/// Reason shown in the desktop's inhibitor list.
const REASON: &str = "riding a GPX route";

/// How the desktop's inhibitor list names us.
const APP_NAME: &str = "rustbike";
const APP_DOMAIN: &str = "io.github.riesemann.rustbike";

/// Does this state need the screen to stay awake?
///
/// Riding does, and so does a pause: a pause is a stop at the side of the road
/// with the computer still running, and the rider is back on the bike within
/// seconds. The start screen and the finish do not — nobody is riding there, and
/// a laptop may go back to sleep.
pub fn wanted(state: RideState) -> bool {
    matches!(state, RideState::Running | RideState::Paused)
}

/// The screen-awake guard, held for as long as the ride lasts.
#[derive(Default)]
pub struct WakeHold {
    enabled: bool,
    guard: Option<keepawake::KeepAwake>,
    /// The desktop refused once. Do not retry every frame (the log would fill
    /// with the same line), but do try again on the next ride.
    refused: bool,
}

impl WakeHold {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            guard: None,
            refused: false,
        }
    }

    /// Is the screen being held awake right now?
    pub fn is_held(&self) -> bool {
        self.guard.is_some()
    }

    /// Take or give up the guard to match `state`, and return the line to log
    /// when that changed (so the window *and* the terminal say whether the
    /// screen is held — and why not, if the desktop said no).
    ///
    /// A refusal is never fatal: the ride continues and the rider wakes the
    /// screen by hand.
    pub fn sync(&mut self, state: RideState) -> Option<String> {
        if !self.enabled || !wanted(state) {
            self.refused = false;
            return release(self.guard.take()).then(|| "screen may sleep again".to_string());
        }
        // Already holding it (or already refused): say nothing, do nothing. The
        // log must not repeat itself once per frame.
        if self.guard.is_some() || self.refused {
            return None;
        }
        match keepawake::Builder::default()
            .display(true)
            .idle(true)
            .reason(REASON)
            .app_name(APP_NAME)
            .app_reverse_domain(APP_DOMAIN)
            .create()
        {
            Ok(guard) => {
                self.guard = Some(guard);
                Some("screen held awake while riding".into())
            }
            Err(err) => {
                self.refused = true;
                Some(format!("screen will keep sleeping: {err}"))
            }
        }
    }
}

impl Drop for WakeHold {
    fn drop(&mut self) {
        // Quitting mid-ride must not leave the desktop inhibited.
        release(self.guard.take());
    }
}

/// Give up a guard, and report whether there was one.
///
/// `keepawake` `unwrap`s the un-inhibit reply in its own `Drop`, so a desktop
/// that has stopped answering (session ending, cookie already gone) would panic
/// — at the end of a ride, which is the worst possible moment. Releasing an
/// inhibitor is not worth a crash, so the drop happens inside `catch_unwind`:
/// this is the *only* place a guard is ever dropped.
fn release(guard: Option<keepawake::KeepAwake>) -> bool {
    let Some(guard) = guard else {
        return false;
    };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || drop(guard)));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn riding_and_pausing_hold_the_screen() {
        assert!(wanted(RideState::Running));
        assert!(wanted(RideState::Paused));
        assert!(!wanted(RideState::Idle));
        assert!(!wanted(RideState::Finished));
    }

    #[test]
    fn the_start_screen_never_touches_the_desktop() {
        let mut hold = WakeHold::new(true);
        assert_eq!(hold.sync(RideState::Idle), None);
        assert!(!hold.is_held());
    }

    #[test]
    fn a_disabled_hold_stays_off() {
        let mut hold = WakeHold::new(false);
        assert_eq!(hold.sync(RideState::Running), None);
        assert!(!hold.is_held());
    }

    /// The desktop's answer differs per machine (a bare container has no session
    /// bus), so this asserts the *invariant* — a guard is held exactly when the
    /// note says so — rather than that KDE granted it. The real grant is checked
    /// on the desktop, see the module docs.
    #[test]
    fn the_ride_takes_the_guard_and_the_finish_gives_it_up() {
        let mut hold = WakeHold::new(true);

        let started = hold.sync(RideState::Running).expect("a note on start");
        let refused = started.starts_with("screen will keep sleeping");
        assert_eq!(
            hold.is_held(),
            !refused,
            "note and guard disagree: {started}"
        );
        assert!(started.starts_with("screen held") || refused);

        // Pausing changes nothing, and saying so twice would be noise.
        assert_eq!(
            hold.sync(RideState::Running),
            None,
            "a held ride must not re-inhibit on every frame"
        );
        assert_eq!(hold.sync(RideState::Paused), None);
        assert_eq!(hold.is_held(), !refused);

        if !refused {
            let done = hold.sync(RideState::Finished).expect("a note on finish");
            assert_eq!(done, "screen may sleep again");
        }
        assert!(!hold.is_held());
        // Nothing left to give up, so nothing left to say.
        assert_eq!(hold.sync(RideState::Finished), None);
    }
}
