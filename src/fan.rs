//! When the fan runs and how fast: watts turned into a wish.
//!
//! The same six watt bands and the same rules as the Home Assistant automation documented in
//! [`docs/home-assistant.md`], moved into the app for the riders who have no Home Assistant — that
//! automation also follows the **speed**, which this rule does not: here the watts are the whole input.
//! Decided here rather than in the worker that talks to the fan, so that what the fan is *supposed* to do
//! can be read (and tested) without a radio.
//!
//! Three rules, and each of them is about a fan being a machine that a rider hears:
//!
//! - **a band has to stand before the fan follows it** ([`crate::config::Fan::hold_secs`], five seconds
//!   in the automation): watts wobble every second, and a fan that chased the wobble would hum all ride;
//! - **only a real change is sent**: the fan gets a command when the speed it should run at differs from
//!   the one it was last asked for, not once per tick;
//! - **a pause is not a stop**: someone who stops for a drink keeps the airflow, while the ride's end and
//!   a running ride without pedals switch the fan off (the automation's `off_when_idle`).
//!
//! What this module does *not* do is believe it knows the fan's state: it remembers only what it last
//! **asked** for. A rider who dials the speed on the fan's own remote is not fought — until the watts
//! move him into another band, which is a change the app has a reason to make.

use std::time::{Duration, Instant};

use crate::ble::fan::Wanted;
use crate::config::Fan;
use crate::ride::RideState;

/// The curve and the ride's state, seen as a wish for the fan.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct FanRule {
    /// The band the fan would follow once it has stood long enough, and since when it has stood. `None`
    /// as the speed means "the fan's business is off" (below the first band, or nobody pedalling).
    candidate: Option<(Option<u8>, Instant)>,
    /// The last wish the app sent — nothing is sent twice.
    asked: Option<Wanted>,
}

impl FanRule {
    pub fn new() -> Self {
        Self::default()
    }

    /// What the fan is to be asked for now, or `None` to leave it alone.
    ///
    /// `power_w` is the rider's watts; `None` (the trainer has not reported any) counts as "nobody
    /// pedalling", which is what the automation treats as off.
    pub fn wish(
        &mut self,
        state: RideState,
        power_w: Option<i16>,
        config: &Fan,
        now: Instant,
    ) -> Option<Wanted> {
        if !config.enabled {
            return None;
        }
        // A pause is not a stop: the fan keeps running as it was.
        if state == RideState::Paused {
            return None;
        }
        // The ride is over, or has not started: no reason to keep the air moving, and no reason to wait.
        if state != RideState::Running {
            self.candidate = None;
            return if config.off_when_idle {
                self.ask(Wanted::Off)
            } else {
                None
            };
        }

        let target = power_w
            .filter(|watts| *watts > 0)
            .and_then(|watts| config.speed_for(f64::from(watts)));
        let stood = match self.candidate {
            Some((band, since)) if band == target => now.saturating_duration_since(since),
            // The band is a new one: it starts standing now, and a wobble back and forth never reaches
            // the hold if it does not last.
            _ => {
                self.candidate = Some((target, now));
                return None;
            }
        };
        if stood < Duration::from_secs_f64(config.hold_secs.max(0.0)) {
            return None;
        }
        let wanted = match target {
            Some(speed) => Wanted::On(speed),
            // A running ride with nobody pedalling: the fan's business is off, like the automation's
            // `below: 10` branch — but only if the rider asked to be switched off at all.
            None if config.off_when_idle => Wanted::Off,
            None => return None,
        };
        self.ask(wanted)
    }

    /// The last wish the app sent, for the status line and the log.
    pub fn asked(&self) -> Option<Wanted> {
        self.asked
    }

    /// Forget what was last asked for, because it did not arrive.
    ///
    /// A wish that went into a worker which was still looking for the fan — or which had just lost it — is a
    /// wish nobody carried out, and *this* rule only speaks on a change. Without forgetting, a fan that was
    /// out of reach for the first five seconds of a ride would stay off for the rest of it: the rule would
    /// believe it had asked, and the band that is standing now is the band it asked for.
    pub fn forget(&mut self) {
        self.asked = None;
        self.candidate = None;
    }

    /// Send a wish unless it is the one that was already sent.
    fn ask(&mut self, wanted: Wanted) -> Option<Wanted> {
        if self.asked == Some(wanted) {
            return None;
        }
        self.asked = Some(wanted);
        Some(wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Fan {
        Fan::default()
    }

    /// Five seconds of a standing band, tick by tick: nothing until the hold is over, then one wish.
    #[test]
    fn a_band_turns_the_fan_on_once_it_has_stood_for_its_five_seconds() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(120), &config, start),
            None,
            "a new band starts standing"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(125),
                &config,
                start + Duration::from_secs(2)
            ),
            None,
            "still standing"
        );
        assert_eq!(rule.asked(), None, "nothing was asked for yet");
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(118),
                &config,
                start + Duration::from_secs(5)
            ),
            Some(Wanted::On(40)),
            "120 W is the 100 W band, and it has stood"
        );
        assert_eq!(rule.asked(), Some(Wanted::On(40)));
    }

    /// The wobble inside a band asks for nothing at all — that is what makes a fan bearable.
    #[test]
    fn the_watt_wobble_inside_a_band_asks_for_nothing() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(210), &config, start),
            None,
            "a band starts standing"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(215),
                &config,
                start + Duration::from_secs(5)
            ),
            Some(Wanted::On(80)),
            "200 W is the 80 % band, and it has stood its five seconds"
        );
        for (offset, watts) in [(7, 205), (8, 199), (9, 214), (10, 201)] {
            assert_eq!(
                rule.wish(
                    RideState::Running,
                    Some(watts),
                    &config,
                    start + Duration::from_secs(offset)
                ),
                None,
                "{watts} W is still the same band"
            );
        }
    }

    /// A band that is left again before the hold runs out never reaches the fan.
    #[test]
    fn a_band_that_is_left_again_before_the_hold_asks_for_nothing() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(120), &config, start),
            None
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(260),
                &config,
                start + Duration::from_secs(4)
            ),
            None,
            "a new band, so the hold starts over"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(265),
                &config,
                start + Duration::from_secs(6)
            ),
            None,
            "one second short of the hold"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(270),
                &config,
                start + Duration::from_secs(9)
            ),
            Some(Wanted::On(100)),
            "and now it has stood"
        );
    }

    /// The end of a ride switches the fan off at once — not after a hold: nobody is sitting in front of
    /// it any more, and the automation does the same.
    #[test]
    fn the_end_of_a_ride_switches_the_fan_off_at_once() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(150), &config, start),
            None
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(150),
                &config,
                start + Duration::from_secs(6)
            ),
            Some(Wanted::On(60))
        );
        assert_eq!(
            rule.wish(
                RideState::Finished,
                Some(150),
                &config,
                start + Duration::from_secs(7)
            ),
            Some(Wanted::Off)
        );
        assert_eq!(
            rule.wish(
                RideState::Finished,
                None,
                &config,
                start + Duration::from_secs(8)
            ),
            None,
            "it is already off - one command is enough"
        );
    }

    /// A pause keeps the airflow: the fan is not spoken to at all.
    #[test]
    fn a_pause_leaves_the_fan_where_it_is() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(260), &config, start),
            None
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(260),
                &config,
                start + Duration::from_secs(6)
            ),
            Some(Wanted::On(100))
        );
        for offset in [7, 30, 300] {
            assert_eq!(
                rule.wish(
                    RideState::Paused,
                    None,
                    &config,
                    start + Duration::from_secs(offset)
                ),
                None,
                "a pause is not a stop"
            );
        }
        assert_eq!(
            rule.asked(),
            Some(Wanted::On(100)),
            "and the fan is still on"
        );
    }

    /// A running ride with nobody pedalling loses the airflow after the hold — and the first band is the
    /// only line between "slow" and "off", so 5 W is off.
    #[test]
    fn below_the_first_band_the_fan_is_switched_off_after_the_hold() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(60), &config, start),
            None
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(60),
                &config,
                start + Duration::from_secs(6)
            ),
            Some(Wanted::On(25))
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(4),
                &config,
                start + Duration::from_secs(12)
            ),
            None,
            "the off band starts standing here"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(0),
                &config,
                start + Duration::from_secs(17)
            ),
            Some(Wanted::Off),
            "five seconds of nobody pedalling"
        );
    }

    /// A rider who switched the fan's own control off in the config (`off_when_idle = false`) never has
    /// it taken away from him — but its speed still follows the watts.
    #[test]
    fn a_fan_that_should_not_be_switched_off_is_only_given_speeds() {
        let mut rule = FanRule::new();
        let config = Fan {
            off_when_idle: false,
            ..config()
        };
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Idle, None, &config, start),
            None,
            "not before the ride"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(260),
                &config,
                start + Duration::from_secs(5)
            ),
            None,
            "the band starts standing"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(260),
                &config,
                start + Duration::from_secs(11)
            ),
            Some(Wanted::On(100))
        );
        assert_eq!(
            rule.wish(
                RideState::Finished,
                None,
                &config,
                start + Duration::from_secs(7)
            ),
            None,
            "and the end of the ride leaves it running"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(2),
                &config,
                start + Duration::from_secs(20)
            ),
            None,
            "nobody pedalling does not switch it off either"
        );
    }

    /// A switched-off fan section does nothing at all, whatever the watts say.
    #[test]
    fn a_switched_off_fan_section_leaves_the_fan_alone() {
        let mut rule = FanRule::new();
        let config = Fan {
            enabled: false,
            ..config()
        };
        let start = Instant::now();
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(300),
                &config,
                start + Duration::from_secs(30)
            ),
            None
        );
        assert_eq!(rule.wish(RideState::Idle, None, &config, start), None);
        assert_eq!(rule.asked(), None);
    }

    /// A wish that did not arrive is asked again: a fan that was out of reach when the band came is not a
    /// fan that stays off for the rest of the ride.
    #[test]
    fn a_wish_that_did_not_arrive_is_asked_again() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(120), &config, start),
            None
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(120),
                &config,
                start + Duration::from_secs(6)
            ),
            Some(Wanted::On(40))
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(125),
                &config,
                start + Duration::from_secs(7)
            ),
            None,
            "the same band asks for nothing twice"
        );

        // The worker says it could not reach the fan: what was asked for never arrived.
        rule.forget();
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(125),
                &config,
                start + Duration::from_secs(8)
            ),
            None,
            "the band starts standing again"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(125),
                &config,
                start + Duration::from_secs(13)
            ),
            Some(Wanted::On(40)),
            "and it is asked for again"
        );
    }

    /// Each speed is asked for once: the same band two ticks in a row is one command, not two.
    #[test]
    fn a_speed_is_asked_for_once() {
        let mut rule = FanRule::new();
        let config = config();
        let start = Instant::now();
        assert_eq!(
            rule.wish(RideState::Running, Some(110), &config, start),
            None
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(110),
                &config,
                start + Duration::from_secs(6)
            ),
            Some(Wanted::On(40))
        );
        for offset in [7, 8, 9, 60] {
            assert_eq!(
                rule.wish(
                    RideState::Running,
                    Some(115),
                    &config,
                    start + Duration::from_secs(offset)
                ),
                None
            );
        }
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(260),
                &config,
                start + Duration::from_secs(70)
            ),
            None,
            "a new band starts standing again"
        );
        assert_eq!(
            rule.wish(
                RideState::Running,
                Some(260),
                &config,
                start + Duration::from_secs(75)
            ),
            Some(Wanted::On(100)),
            "a higher band is a change, and it may be sent"
        );
    }
}
