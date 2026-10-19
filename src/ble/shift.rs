//! Virtual shifting: which gear the ride is in and what a Click-puck press does.
//!
//! The trainer **never reports a gear back** — not on any channel — so this is
//! the only place the current gear exists. The direction of a press comes from
//! the **button bit**, never from which shell sent the frame.
//!
//! A press is an **edge**, not a frame count. Measured at the handlebar, one tap
//! of a paddle sends 3–4 identical frames ~100 ms apart and then idle frames,
//! and with both shells up the pair's relay adds its own copy of the same press.
//! Counting frames therefore turned one tap into four gears (measured 2026-10-14:
//! gear 8 → 4 → 1 from two taps). Instead the shifter holds the **state**: only
//! the transition from *released* to *pressed* shifts a gear, and a frame that
//! contradicts the held direction inside [`FLIP_WINDOW`] is that same press with
//! the other shell's bit, not a new one.
//!
//! Nothing here touches Bluetooth: it turns presses into frames to write, which
//! makes it unit-testable and reusable by the probe and the GUI alike.

use std::time::{Duration, Instant};

use crate::ble::zwift::{self, ControllerMessage};

/// Highest gear in Zwift's table.
pub const MAX_GEAR: usize = zwift::GEAR_RATIOS.len();

/// How long a held direction keeps swallowing frames — including ones that carry
/// the *other* paddle's bit, which is how the pair's relay of the same physical
/// press can arrive. A real second tap is further away: the press phase itself
/// lasts ~300 ms and only then do idle frames re-arm the next edge.
const FLIP_WINDOW: Duration = Duration::from_millis(200);

/// The safety net for a press that never releases. The idle frames after a tap
/// are what re-arm the shifter; should a puck ever stop sending them, a locked
/// direction would be exactly the fault this rule exists to kill, so the same
/// direction counts as a new press once it has been held this long.
const HOLD_WINDOW: Duration = Duration::from_millis(1000);

/// A Zwift controller taking part in the session.
///
/// Only its name matters here now: the direction comes from the button bit, and
/// a press is an edge, so which shell sent a frame decides nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Controller {
    pub id: String,
    pub label: String,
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

/// What one controller frame did to the gear.
#[derive(Debug, Clone, PartialEq)]
pub enum Press {
    /// A real shift: this is the frame to write to `VS_WRITE`.
    Shift(Shift),
    /// Nothing to shift, with the reason — so that a shifter that stays silent
    /// on a real press can say *why* instead of swallowing it.
    Ignored(Ignored),
}

/// Why a frame did not shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ignored {
    /// No button in the frame: an idle, battery or unknown message. An idle
    /// frame is also what *releases* the shifter, so the next press is a new one.
    NotAButton,
    /// The same press arriving again: the puck repeats its frame while the
    /// paddle is down, and the pair's relay sends its own copy.
    Repeat,
    /// The press asked for the gear it is already in (an end of the range).
    NoChange,
}

impl Ignored {
    pub fn as_str(self) -> &'static str {
        match self {
            Ignored::NotAButton => "no button in the frame",
            Ignored::Repeat => "the same press again (repeat or the pair's relay)",
            Ignored::NoChange => "already in that gear (the end of the range)",
        }
    }
}

/// Condenses one press's repeat frames into a single log line.
///
/// A press does not arrive as one frame: the puck repeats it while the paddle is
/// down (measured at the handlebar: **5–15** identical frames per press, plus the
/// pair's relay). Printing a line per frame buries the faults the log exists for
/// — the first ride test produced pages of "press ignored" around the gear
/// changes, which is exactly backwards. So a burst reports itself once, and the
/// number of swallowed frames is only mentioned when the burst produced *no*
/// shift, because that is the case worth looking at.
#[derive(Debug, Default)]
pub struct RepeatLog {
    frames: u32,
    reported: bool,
    shifted: bool,
}

impl RepeatLog {
    /// A repeat frame arrived. `true` when it is the first of its burst.
    pub fn repeated(&mut self) -> bool {
        self.frames += 1;
        if self.reported {
            return false;
        }
        self.reported = true;
        true
    }

    /// The burst shifted a gear: its repeats are accounted for.
    pub fn shifted(&mut self) {
        self.frames = 0;
        self.reported = false;
        self.shifted = true;
    }

    /// Every paddle is released. Returns the number of repeat frames that arrived
    /// without a shift, when there were any.
    pub fn released(&mut self) -> Option<u32> {
        let unanswered = (!self.shifted && self.frames > 0).then_some(self.frames);
        self.frames = 0;
        self.reported = false;
        self.shifted = false;
        unanswered
    }
}

/// The press the shifter is in right now.
struct Held {
    /// `+1` or `-1`.
    direction: i32,
    /// When the last frame of this press arrived.
    last_frame: Instant,
    /// When the press started — the clock the safety net runs on.
    started: Instant,
}

/// The gear state of a ride.
pub struct Shifter {
    gear: usize,
    last_sent: Option<usize>,
    /// `None` while every paddle is released — the edge that shifts a gear.
    held: Option<Held>,
    controllers: Vec<Controller>,
}

impl Shifter {
    pub fn new(default_gear: usize) -> Self {
        Self {
            gear: default_gear.clamp(1, MAX_GEAR),
            last_sent: None,
            held: None,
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
    /// The list must be built from **successful connects**, not from the scan:
    /// only a controller that is really there may appear in the log's labels.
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

    /// A notification from a Zwift controller: the shift it caused, or why it
    /// caused none.
    ///
    /// One physical tap is a burst of the same press frames; only the edge from
    /// released to pressed shifts a gear. An idle frame releases the shifter, and
    /// a *contradicting* direction only counts once the held one is older than
    /// [`FLIP_WINDOW`] — inside that window it is this same press carrying the
    /// pair's other bit, and counting it would undo the shift just made.
    pub fn press(&mut self, id: &str, message: ControllerMessage, now: Instant) -> Press {
        let ControllerMessage::Keypad(keypad) = message else {
            return Press::Ignored(Ignored::NotAButton);
        };
        // The `B` button of the right shell shifts down as well: it is the one
        // button that always works, because the left paddle needs Zwift's daily
        // unlock while `B` does not (the same remap BikeControl offers).
        let direction = if keypad.plus {
            1
        } else if keypad.minus || keypad.b {
            -1
        } else {
            0
        };
        if direction == 0 {
            // Every paddle released: the next press is a new edge.
            self.held = None;
            return Press::Ignored(Ignored::NotAButton);
        }
        if let Some(held) = &self.held {
            // The same direction is the same press while it is freshly held; a
            // contradicting direction inside the flip window is that press
            // carrying the pair's other bit.
            let same = held.direction == direction;
            let age =
                now.saturating_duration_since(if same { held.started } else { held.last_frame });
            let window = if same { HOLD_WINDOW } else { FLIP_WINDOW };
            if age <= window {
                self.held = Some(Held {
                    direction: held.direction,
                    last_frame: now,
                    started: held.started,
                });
                return Press::Ignored(Ignored::Repeat);
            }
        }
        self.held = Some(Held {
            direction,
            last_frame: now,
            started: now,
        });
        let label = self
            .controllers
            .iter()
            .find(|controller| controller.id == id)
            .map(|controller| controller.label.clone());
        let target = (self.gear as i32 + direction).clamp(1, MAX_GEAR as i32) as usize;
        match self.shift(target, label) {
            Some(shift) => Press::Shift(shift),
            None => Press::Ignored(Ignored::NoChange),
        }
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
            ..Default::default()
        })
    }

    fn minus() -> ControllerMessage {
        ControllerMessage::Keypad(Keypad {
            minus: true,
            ..Default::default()
        })
    }

    fn idle() -> ControllerMessage {
        ControllerMessage::Keypad(Keypad::default())
    }

    /// The `B` button of the right Click v2 shell.
    fn b_button() -> ControllerMessage {
        ControllerMessage::Keypad(Keypad {
            b: true,
            ..Default::default()
        })
    }

    fn pair() -> Vec<Controller> {
        vec![
            Controller {
                id: "right".into(),
                label: "Zwift Click v2 (right shell)".into(),
            },
            Controller {
                id: "left".into(),
                label: "Zwift Click v2 (left shell)".into(),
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

    /// The shift a frame caused, or `None` — the tests care about both.
    fn shifted(press: Press) -> Option<Shift> {
        match press {
            Press::Shift(shift) => Some(shift),
            Press::Ignored(_) => None,
        }
    }

    /// Why a frame shifted nothing.
    fn why(press: Press) -> Ignored {
        match press {
            Press::Ignored(why) => why,
            Press::Shift(shift) => panic!("expected no shift, got gear {}", shift.gear),
        }
    }

    /// The measured shape of one tap, frozen as a test: four identical press
    /// frames ~100 ms apart, then the release. Counting frames made that four
    /// gears (seen at the handlebar: 8 → 4 → 1 from two taps).
    #[test]
    fn one_tap_shifts_exactly_one_gear() {
        let mut shifter = Shifter::new(8);
        shifter.handshake();
        shifter.set_controllers(pair());
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let first = shifted(shifter.press("left", minus(), at(0))).expect("a shift");
        assert_eq!(first.gear, 7);
        assert_eq!(first.direction, "easier");
        for ms in [90, 210, 300] {
            assert_eq!(
                why(shifter.press("left", minus(), at(ms))),
                Ignored::Repeat,
                "frame {ms} ms into the same tap"
            );
        }
        // The release re-arms the shifter, and the *next* tap shifts again.
        assert_eq!(
            why(shifter.press("left", idle(), at(390))),
            Ignored::NotAButton
        );
        let second = shifted(shifter.press("left", minus(), at(500))).expect("a second tap");
        assert_eq!(second.gear, 6);
    }

    /// The pair's relay is a second copy of the same press from the other shell,
    /// with no idle frame in between — it must not shift a second gear.
    #[test]
    fn the_pairs_relay_of_the_same_press_does_not_shift_again() {
        let mut shifter = Shifter::new(8);
        shifter.handshake();
        shifter.set_controllers(pair());
        let t0 = Instant::now();
        assert_eq!(shifted(shifter.press("right", plus(), t0)).unwrap().gear, 9);
        assert_eq!(
            why(shifter.press("left", plus(), t0 + Duration::from_millis(30))),
            Ignored::Repeat
        );
        assert_eq!(shifter.gear(), 9, "one press, one gear");
    }

    /// A frame carrying the *other* bit inside the same press window is that same
    /// press — counting it would undo the shift that was just made.
    #[test]
    fn a_flipped_bit_inside_the_press_window_is_the_same_press() {
        let mut shifter = Shifter::new(8);
        shifter.handshake();
        shifter.set_controllers(pair());
        let t0 = Instant::now();
        assert_eq!(shifted(shifter.press("right", plus(), t0)).unwrap().gear, 9);
        assert_eq!(
            why(shifter.press("right", minus(), t0 + Duration::from_millis(120))),
            Ignored::Repeat
        );
        assert_eq!(shifter.gear(), 9, "the upshift stands");
    }

    /// Both shells are not needed for both directions: whichever shell is up
    /// shifts, because the direction comes from the bit alone.
    #[test]
    fn a_single_shell_shifts_both_directions() {
        let mut shifter = Shifter::new(8);
        shifter.handshake();
        shifter.set_controllers(vec![Controller {
            id: "left".into(),
            label: "Zwift Click v2 (left shell)".into(),
        }]);
        let t0 = Instant::now();
        assert_eq!(shifted(shifter.press("left", plus(), t0)).unwrap().gear, 9);
        assert!(shifted(shifter.press("left", idle(), t0)).is_none());
        let down = shifted(shifter.press("left", minus(), t0 + Duration::from_millis(500)))
            .expect("the other direction after the release");
        assert_eq!(down.gear, 8);
    }

    /// The safety net: a press whose release frame never comes must not lock the
    /// direction for the rest of the ride — that would be the same fault, just
    /// from the other side.
    #[test]
    fn a_press_that_never_releases_re_arms_after_a_second() {
        let mut shifter = Shifter::new(8);
        shifter.handshake();
        shifter.set_controllers(pair());
        let t0 = Instant::now();
        assert_eq!(shifted(shifter.press("left", minus(), t0)).unwrap().gear, 7);
        // No idle frame at all, but more than the hold window later: a new press.
        let again = shifted(shifter.press("left", minus(), t0 + Duration::from_millis(1200)))
            .expect("a fresh press");
        assert_eq!(again.gear, 6);
    }

    /// The real trace, captured at the handlebar on 2026-10-14 (left shell, three
    /// taps: bursts of three `−` frames ~100 ms apart, each followed by idle
    /// frames). The old frame-counting rule turned those three taps into ten
    /// shifts — 8 → 4 → 1 and then nothing. Real bytes, through the real parser
    /// and the real rule: it has to be three gears.
    #[test]
    fn the_measured_tap_trace_shifts_three_gears() {
        let trace: [(u64, &str); 31] = [
            (0, "23 08 FF FD FF FF 0F"),
            (90, "23 08 FF FD FF FF 0F"),
            (210, "23 08 FF FD FF FF 0F"),
            (300, "23 08 FF FD FF FF 0F"),
            (420, "23 08 FF FF FF FF 0F"),
            (510, "23 08 FF FF FF FF 0F"),
            (600, "23 08 FF FF FF FF 0F"),
            (720, "23 08 FF FF FF FF 0F"),
            (810, "23 08 FF FF FF FF 0F"),
            (930, "23 08 FF FF FF FF 0F"),
            (1020, "23 08 FF FF FF FF 0F"),
            (1140, "23 08 FF FF FF FF 0F"),
            (1230, "23 08 FF FF FF FF 0F"),
            (1320, "23 08 FF FF FF FF 0F"),
            (8850, "23 08 FF FD FF FF 0F"),
            (8940, "23 08 FF FD FF FF 0F"),
            (9090, "23 08 FF FD FF FF 0F"),
            (9180, "23 08 FF FF FF FF 0F"),
            (9270, "23 08 FF FF FF FF 0F"),
            (9360, "23 08 FF FF FF FF 0F"),
            (9450, "23 08 FF FF FF FF 0F"),
            (9570, "23 08 FF FF FF FF 0F"),
            (9660, "23 08 FF FF FF FF 0F"),
            (9810, "23 08 FF FF FF FF 0F"),
            (9900, "23 08 FF FF FF FF 0F"),
            (9990, "23 08 FF FF FF FF 0F"),
            (10080, "23 08 FF FF FF FF 0F"),
            (10890, "23 08 FF FD FF FF 0F"),
            (10980, "23 08 FF FD FF FF 0F"),
            (11070, "23 08 FF FD FF FF 0F"),
            (11190, "23 08 FF FF FF FF 0F"),
        ];
        let mut shifter = Shifter::new(8);
        shifter.handshake();
        shifter.set_controllers(pair());
        let t0 = Instant::now();
        let mut gears = Vec::new();
        for (ms, hex) in trace {
            let bytes: Vec<u8> = hex
                .split(' ')
                .map(|byte| u8::from_str_radix(byte, 16).expect("hex"))
                .collect();
            let message = zwift::parse_controller_message(&bytes).expect("a controller frame");
            if let Press::Shift(shift) =
                shifter.press("left", message, t0 + Duration::from_millis(ms))
            {
                gears.push(shift.gear);
            }
        }
        assert_eq!(gears, vec![7, 6, 5], "three taps, three gears");
    }

    /// Downshifting without Zwift's daily unlock: the left paddle is locked to
    /// Zwift on a Click v2, but the right shell's `B` button is not — so `B`
    /// shifts down, exactly the remap the reference app uses (see
    /// `bikecontrol.app/blog/zwift-click-v2-with-other-trainer-apps`).
    #[test]
    fn the_b_button_shifts_down_without_an_unlock() {
        let mut shifter = Shifter::new(8);
        shifter.handshake();
        shifter.set_controllers(vec![Controller {
            id: "right".into(),
            label: "Zwift Click v2 (right shell)".into(),
        }]);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let down = shifted(shifter.press("right", b_button(), t0)).expect("a shift");
        assert_eq!(down.gear, 7);
        assert_eq!(down.direction, "easier");
        // A face button repeats its frame on one tap just like a paddle does.
        assert_eq!(
            why(shifter.press("right", b_button(), at(100))),
            Ignored::Repeat
        );
        assert!(shifted(shifter.press("right", idle(), at(300))).is_none());
        // And the paddle still shifts up afterwards.
        let up = shifted(shifter.press("right", plus(), at(600))).expect("a shift");
        assert_eq!(up.gear, 8);
    }

    #[test]
    fn idle_frames_and_buttons_are_ignored() {
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        shifter.set_controllers(pair());
        assert_eq!(
            why(shifter.press("right", idle(), Instant::now())),
            Ignored::NotAButton
        );
        assert_eq!(
            why(shifter.press("right", ControllerMessage::Empty, Instant::now())),
            Ignored::NotAButton
        );
    }

    /// At the end of the range a press is not a fault, but it is also not a
    /// shift — and the log has to be able to tell the difference.
    #[test]
    fn a_press_at_the_end_of_the_range_says_so() {
        let mut shifter = Shifter::new(1);
        shifter.handshake();
        shifter.set_controllers(pair());
        assert_eq!(
            why(shifter.press("left", minus(), Instant::now())),
            Ignored::NoChange
        );
    }

    #[test]
    fn a_controller_is_only_added_once() {
        let mut shifter = Shifter::new(12);
        assert!(!shifter.has_controllers());
        let right = Controller {
            id: "right".into(),
            label: "right".into(),
        };
        shifter.add_controller(right.clone());
        shifter.add_controller(right);
        assert!(shifter.has_controllers());
        shifter.handshake();
        let shift =
            shifted(shifter.press("right", plus(), Instant::now())).expect("a single shell shifts");
        assert_eq!(shift.gear, 13);
    }

    /// A press arrives as a burst of identical frames: the log has to say
    /// something about the burst, not about every frame of it — and the one case
    /// worth a number is a burst that never produced a shift.
    #[test]
    fn a_burst_of_repeats_reports_itself_once() {
        let mut log = RepeatLog::default();
        assert!(log.repeated(), "the first frame of the burst is reported");
        let silent: Vec<bool> = (0..9).map(|_| log.repeated()).collect();
        assert!(
            silent.iter().all(|reported| !reported),
            "the rest of the burst stays quiet"
        );
        assert_eq!(log.released(), Some(10), "ten frames, no shift");

        log.repeated();
        log.shifted();
        assert_eq!(log.released(), None, "a burst that shifted needs no number");
    }

    #[test]
    fn a_lost_controller_is_dropped() {
        let mut shifter = Shifter::new(12);
        shifter.handshake();
        shifter.set_controllers(pair());
        shifter.peer_lost("right");
        assert!(shifter.has_controllers(), "the left shell is still there");
        // The surviving shell's label is the one that reaches the log.
        let shift =
            shifted(shifter.press("left", minus(), Instant::now())).expect("a shift from the left");
        assert_eq!(shift.gear, 11);
        assert_eq!(shift.label.as_deref(), Some("Zwift Click v2 (left shell)"));
    }
}
