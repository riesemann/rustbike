//! Virtual shifting: which gear the ride is in and what a Click-puck press does.
//!
//! The trainer **never reports a gear back** — not on any channel — so this is
//! the only place the current gear exists. The direction of a press comes from
//! the **button bit**, never from which shell sent the frame: a Click v2 pair
//! reports both paddles, so one press arrives twice and has to be told apart
//! from a repeat. That is the ownership rule below.
//!
//! Nothing here touches Bluetooth: it turns presses into frames to write, which
//! makes it unit-testable and reusable by the probe and the GUI alike.

use std::time::{Duration, Instant};

use crate::ble::zwift::{self, ControllerMessage};

/// Highest gear in Zwift's table.
pub const MAX_GEAR: usize = zwift::GEAR_RATIOS.len();

/// How close two frames from the *same* shell are to count as one physical press.
///
/// A shell repeats the very same frame inside one tick; a *held* paddle repeats
/// every ~100 ms instead. This window must **not** be used to filter the pair's
/// relay between the two shells — those frames drift apart by up to ~100 ms —
/// which is why ownership, not the clock, decides that case.
const PRESS_WINDOW: Duration = Duration::from_millis(50);

/// A Zwift controller taking part in the session.
#[derive(Debug, Clone, PartialEq)]
pub struct Controller {
    pub id: String,
    pub label: String,
    /// Which shell: `+1` carries the `+` paddle, `-1` the `−`, `None` for a
    /// single-unit Click v1.
    pub side: Option<i32>,
}

/// What a shift produced: the new gear and the frame to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Shift {
    pub gear: usize,
    /// The frame to write to `VS_WRITE`.
    pub frame: Vec<u8>,
    /// `harder`, `easier` or `set`.
    pub direction: &'static str,
    /// Which controller asked for it, when one did.
    pub label: Option<String>,
}

/// The gear state of a ride.
pub struct Shifter {
    gear: usize,
    last_sent: Option<usize>,
    last_press: Option<(Instant, i32)>,
    controllers: Vec<Controller>,
}

impl Shifter {
    pub fn new(default_gear: usize) -> Self {
        Self {
            gear: default_gear.clamp(1, MAX_GEAR),
            last_sent: None,
            last_press: None,
            controllers: Vec::new(),
        }
    }

    pub fn gear(&self) -> usize {
        self.gear
    }

    /// The ratio of the current gear, as a plain number (for display).
    pub fn ratio(&self) -> f64 {
        self.ratio_scaled() as f64 / 10_000.0
    }

    fn ratio_scaled(&self) -> u64 {
        let index = self.gear.saturating_sub(1).min(MAX_GEAR - 1);
        zwift::gear_ratio_scaled(zwift::GEAR_RATIOS[index])
    }

    fn gear_frame(&self) -> Vec<u8> {
        zwift::gear_change(self.ratio_scaled())
    }

    /// The controllers that are part of the session.
    pub fn set_controllers(&mut self, controllers: Vec<Controller>) {
        self.controllers = controllers;
    }

    /// Add a controller that has actually connected.
    ///
    /// The list must be built from **successful connects**, not from the scan: a
    /// shell that was seen advertising but failed to connect would otherwise
    /// count as "up", and the ownership rule would then drop the other shell's
    /// relay — leaving no working shifter at all.
    pub fn add_controller(&mut self, controller: Controller) {
        if !self.controllers.iter().any(|c| c.id == controller.id) {
            self.controllers.push(controller);
        }
    }

    /// Whether any controller is connected.
    pub fn has_controllers(&self) -> bool {
        !self.controllers.is_empty()
    }

    /// A controller left the session.
    pub fn peer_lost(&mut self, id: &str) {
        self.controllers.retain(|controller| controller.id != id);
    }

    /// Frames to open the shifting channel and set the start gear.
    ///
    /// The trainer ignores its virtual-shifting channel until it has been sent
    /// the bare `RideOn`; only then does a gear frame do anything.
    pub fn handshake(&mut self) -> Vec<Vec<u8>> {
        self.last_sent = Some(self.gear);
        vec![zwift::RIDE_ON_REQUESTS[0].to_vec(), self.gear_frame()]
    }

    /// Select a gear outright.
    pub fn set_gear(&mut self, gear: usize) -> Option<Shift> {
        self.shift(gear, None)
    }

    /// One gear up (`+1`) or down (`-1`).
    pub fn step(&mut self, direction: i32) -> Option<Shift> {
        let target = (self.gear as i32 + direction).clamp(1, MAX_GEAR as i32) as usize;
        self.shift(target, None)
    }

    /// A notification from a Zwift controller; `None` when it is not a shift.
    pub fn on_controller(
        &mut self,
        id: &str,
        message: ControllerMessage,
        now: Instant,
    ) -> Option<Shift> {
        let ControllerMessage::Keypad(keypad) = message else {
            return None;
        };
        let direction = if keypad.plus {
            1
        } else if keypad.minus {
            -1
        } else {
            0
        };
        if direction == 0 {
            return None;
        }
        // The pair's relay: the owning shell reports the same press, whenever it
        // gets round to it. Only accept the other shell's frame when the owner
        // is not in the session (one puck switched on, or it is reconnecting).
        if self.owner_is_up(direction) && !self.owns_direction(id, direction) {
            return None;
        }
        if let Some((at, seen)) = self.last_press
            && seen == direction
            && now.saturating_duration_since(at) <= PRESS_WINDOW
        {
            return None;
        }
        self.last_press = Some((now, direction));
        let label = self
            .controllers
            .iter()
            .find(|controller| controller.id == id)
            .map(|controller| controller.label.clone());
        let target = (self.gear as i32 + direction).clamp(1, MAX_GEAR as i32) as usize;
        self.shift(target, label)
    }

    /// Which shell *owns* a direction: the right one carries the `+` paddle, the
    /// left one the `−`. Only the owner's frame is a press.
    fn owns_direction(&self, id: &str, direction: i32) -> bool {
        self.controllers
            .iter()
            .find(|controller| controller.id == id)
            .and_then(|controller| controller.side)
            == Some(direction)
    }

    /// Whether the shell that owns this direction is part of the session.
    fn owner_is_up(&self, direction: i32) -> bool {
        self.controllers
            .iter()
            .any(|controller| controller.side == Some(direction))
    }

    fn shift(&mut self, gear: usize, label: Option<String>) -> Option<Shift> {
        let gear = gear.clamp(1, MAX_GEAR);
        // Nothing to do when we are already in this gear and the trainer knows.
        if gear == self.gear && self.last_sent == Some(gear) {
            return None;
        }
        let direction = match self.last_sent {
            Some(previous) if previous < gear => "harder",
            Some(previous) if previous > gear => "easier",
            _ => "set",
        };
        self.gear = gear;
        self.last_sent = Some(gear);
        Some(Shift {
            gear,
            frame: self.gear_frame(),
            direction,
            label,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ble::zwift::Keypad;

    fn plus() -> ControllerMessage {
        ControllerMessage::Keypad(Keypad {
            plus: true,
            minus: false,
        })
    }

    fn minus() -> ControllerMessage {
        ControllerMessage::Keypad(Keypad {
            minus: true,
            plus: false,
        })
    }

    fn idle() -> ControllerMessage {
        ControllerMessage::Keypad(Keypad::default())
    }

    fn pair() -> Vec<Controller> {
        vec![
            Controller {
                id: "right".into(),
                label: "Zwift Click v2 (right shell)".into(),
                side: Some(1),
            },
            Controller {
                id: "left".into(),
                label: "Zwift Click v2 (left shell)".into(),
                side: Some(-1),
            },
        ]
    }

    #[test]
    fn the_handshake_opens_the_channel_then_sets_the_gear() {
        let mut shifter = Shifter::new(12);
        let frames = shifter.handshake();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0], zwift::RIDE_ON_REQUESTS[0].to_vec());
        assert_eq!(
            frames[1],
            zwift::gear_change(zwift::gear_ratio_scaled(zwift::GEAR_RATIOS[11]))
        );
        // The gear is now known to the trainer; setting it again is a no-op.
        assert!(shifter.set_gear(12).is_none());
    }

    #[test]
    fn stepping_moves_one_gear_at_a_time() {
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        let up = shifter.step(1).expect("a shift");
        assert_eq!(up.gear, 13);
        assert_eq!(up.direction, "harder");
        let down = shifter.step(-1).expect("a shift");
        assert_eq!(down.gear, 12);
        assert_eq!(down.direction, "easier");
        // The ends clamp.
        let mut top = Shifter::new(MAX_GEAR);
        top.handshake();
        assert!(top.step(1).is_none(), "already at the top gear");
        let mut bottom = Shifter::new(1);
        bottom.handshake();
        assert!(bottom.step(-1).is_none(), "already at the bottom gear");
    }

    #[test]
    fn a_press_from_the_owning_shell_shifts_but_the_relay_does_not() {
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        shifter.set_controllers(pair());
        let t0 = Instant::now();
        // The right shell owns `+`.
        let shift = shifter
            .on_controller("right", plus(), t0)
            .expect("a shift from the owner");
        assert_eq!(shift.gear, 13);
        // The left shell repeats the same press — the pair's relay, not a press.
        assert!(shifter.on_controller("left", plus(), t0).is_none());
        // The left shell owns `−`.
        let down = shifter
            .on_controller("left", minus(), t0)
            .expect("a shift from the owner");
        assert_eq!(down.gear, 12);
    }

    #[test]
    fn the_relay_counts_when_the_owning_shell_is_absent() {
        // Only the left puck is switched on; the right one's press can only
        // arrive as the left shell's relay, so it has to count.
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        shifter.set_controllers(vec![Controller {
            id: "left".into(),
            label: "Zwift Click v2 (left shell)".into(),
            side: Some(-1),
        }]);
        let shift = shifter
            .on_controller("left", plus(), Instant::now())
            .expect("the relay must count");
        assert_eq!(shift.gear, 13);
    }

    #[test]
    fn a_repeat_inside_the_press_window_is_swallowed() {
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        shifter.set_controllers(pair());
        let t0 = Instant::now();
        assert!(shifter.on_controller("right", plus(), t0).is_some());
        // The same shell repeats its own frame 20 ms later: one physical press.
        assert!(
            shifter
                .on_controller("right", plus(), t0 + Duration::from_millis(20))
                .is_none()
        );
        // A held paddle repeats ~100 ms later: that is a real second shift.
        let again = shifter
            .on_controller("right", plus(), t0 + Duration::from_millis(120))
            .expect("a held paddle shifts again");
        assert_eq!(again.gear, 14);
    }

    #[test]
    fn idle_frames_and_buttons_are_ignored() {
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        shifter.set_controllers(pair());
        assert!(
            shifter
                .on_controller("right", idle(), Instant::now())
                .is_none()
        );
        assert!(
            shifter
                .on_controller("right", ControllerMessage::Empty, Instant::now())
                .is_none()
        );
    }

    #[test]
    fn a_controller_is_only_added_once() {
        let mut shifter = Shifter::new(12);
        assert!(!shifter.has_controllers());
        let right = Controller {
            id: "right".into(),
            label: "right".into(),
            side: Some(1),
        };
        shifter.add_controller(right.clone());
        shifter.add_controller(right);
        assert!(shifter.has_controllers());
        // The relay still counts with a single shell: `+` shifts.
        shifter.handshake();
        let shift = shifter
            .on_controller("right", plus(), Instant::now())
            .expect("a single shell shifts its own direction");
        assert_eq!(shift.gear, 13);
    }

    #[test]
    fn a_lost_controller_leaves_the_owner_rule() {
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        shifter.set_controllers(pair());
        shifter.peer_lost("right");
        // The right shell is gone, so the left shell's relay is the press.
        let shift = shifter
            .on_controller("left", plus(), Instant::now())
            .expect("the surviving shell's relay counts");
        assert_eq!(shift.gear, 13);
    }
}
