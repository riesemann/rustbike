//! The ride engine: it turns the trainer's reported speed into a position on
//! the route, looks the slope up there and hands the grade back to be sent.
//!
//! Everything here is a pure state machine over `tick(dt, inputs)`: no clock, no
//! Bluetooth, no I/O. That is what makes the engine testable and replayable —
//! the same code runs against a recorded JSONL of trainer frames (M0) and
//! against the live device.

use serde::{Deserialize, Serialize};

use crate::config::Ride as RideConfig;
use crate::route::profile::ElevationProfile;

/// Where a ride currently is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RideState {
    #[default]
    Idle,
    Running,
    Paused,
    Finished,
}

/// The trainer inputs for one tick — what the BLE worker reports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Inputs {
    pub speed_kmh: f64,
    #[serde(default)]
    pub power_w: Option<i16>,
    #[serde(default)]
    pub cadence_rpm: Option<f64>,
    #[serde(default)]
    pub heart_rate_bpm: Option<u16>,
}

/// One input frame as it is recorded by the probe and read back by the replay.
/// `t` is the seconds since the session start, so the replay can rebuild `dt`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct InputFrame {
    pub t: f64,
    #[serde(flatten)]
    pub inputs: Inputs,
}

/// One recorded sample — what lands in the journal and, at the end, in the TCX.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    /// Wall-clock seconds since the start (includes pauses).
    pub wall_s: f64,
    /// Moving time in seconds (pauses excluded).
    pub elapsed_s: f64,
    pub distance_m: f64,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub elevation_m: Option<f64>,
    /// The route's real gradient here.
    pub gradient_real_pct: f64,
    /// The gradient actually sent (after difficulty scaling and ramping).
    pub gradient_ridden_pct: f64,
    pub speed_kmh: f64,
    pub power_w: Option<i16>,
    pub cadence_rpm: Option<f64>,
    pub heart_rate_bpm: Option<u16>,
    /// True when the sample was taken while the ride was auto-paused.
    pub paused: bool,
}

/// What the ride is scaled with: the route's difficulty and the surface's own
/// resistance.
///
/// The difficulty multiplies the route's gradient (`0.5` = half the climbs), which
/// is what the flag has always meant. The surface adds a **constant** term, because
/// that is what a surface does: rolling resistance is a force (`crr · m · g`) that
/// does not care about the gradient or the direction, so it costs the same on the
/// flat and on a descent.
///
/// It is sent as an *equivalent gradient* — `crr = 0.012` is `+1.2 %` — rather than
/// through FTMS's own rolling-resistance field, because the gradient is the channel
/// this app has *seen* the trainer obey (1358 accepted `0x11` frames on the test
/// ride); whether the KICKR honours the Crr field is unknown. Same force either way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resistance {
    /// Multiplier on the route's own gradient.
    pub difficulty: f64,
    /// Constant extra gradient in percent — the surface's rolling resistance.
    pub surface_pct: f64,
    /// Constant extra gradient in percent from the **gear**.
    ///
    /// A gear is not a gear on this trainer: the KICKR CORE 2 does not apply the ratios this app
    /// sends over Zwift's shifting channel (measured 2026-10-31 — metres per crank turn stayed at
    /// 7.1 while the app's gear went 10 → 18, in rides with the Click pucks *and* with a handlebar
    /// remote). What it does obey is the slope, which is verified over whole rides, so a shift is
    /// sent as a constant gradient here — the same thing the third-party apps do ("sets the
    /// trainer's resistance for each gear"). `0` leaves the gear as a number in the log only.
    pub gear_pct: f64,
}

/// The extra gradient a gear is worth, relative to the gear the ride started in.
///
/// Up is harder, as on the bike: one step is `per_step` percent, and the starting gear is the
/// neutral point, so a ride feels exactly as calibrated until the rider shifts.
pub fn gear_offset_pct(gear: usize, neutral: usize, per_step: f64) -> f64 {
    (gear as f64 - neutral as f64) * per_step
}

impl Resistance {
    /// A ride with nothing but the route's own gradients.
    pub const NONE: Self = Self {
        difficulty: 1.0,
        surface_pct: 0.0,
        gear_pct: 0.0,
    };

    /// Just a difficulty, no surface term (`--difficulty` on its own).
    pub fn of(difficulty: f64) -> Self {
        Self {
            difficulty,
            surface_pct: 0.0,
            gear_pct: 0.0,
        }
    }

    /// The gradient to send for a route gradient of `route_pct`.
    pub fn sent_pct(&self, route_pct: f64) -> f64 {
        route_pct * self.difficulty + self.surface_pct + self.gear_pct
    }
}

/// What one tick produced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    /// A grade to send to the trainer (already difficulty-scaled and ramped),
    /// emitted at the configured send rate.
    pub grade: Option<f64>,
    /// A sample to record, emitted at 1 Hz.
    pub sample: Option<Sample>,
}

/// The ride engine.
pub struct RideEngine {
    profile: ElevationProfile,
    resistance: Resistance,
    ramp_pct_per_s: f64,
    autopause_kmh: f64,
    autopause_watts: f64,
    grade_send_hz: f64,
    record_gps: bool,

    state: RideState,
    position_m: f64,
    wall_s: f64,
    elapsed_s: f64,
    /// The grade currently sent, moved towards the target at the ramp rate.
    grade_sent_pct: f64,
    since_sample: f64,
    since_grade: f64,
}

impl RideEngine {
    /// Build an engine for a finished profile.
    pub fn new(
        profile: ElevationProfile,
        cfg: &RideConfig,
        resistance: Resistance,
        record_gps: bool,
    ) -> Self {
        Self {
            profile,
            resistance,
            ramp_pct_per_s: cfg.grade_ramp_pct_per_s,
            autopause_kmh: cfg.autopause_kmh,
            autopause_watts: cfg.autopause_watts,
            grade_send_hz: cfg.grade_send_hz.max(0.1),
            record_gps,
            state: RideState::Idle,
            position_m: 0.0,
            wall_s: 0.0,
            elapsed_s: 0.0,
            grade_sent_pct: 0.0,
            since_sample: 0.0,
            since_grade: 0.0,
        }
    }

    /// Change what the ride is scaled with, mid-ride: the "this feels wrong" knob.
    ///
    /// The next tick ramps towards the new target at the usual rate, so the trainer never
    /// gets a step — a rider tuning the resistance by feel should feel it change, not be
    /// kicked by it.
    pub fn set_resistance(&mut self, resistance: Resistance) {
        self.resistance = resistance;
    }

    pub fn state(&self) -> RideState {
        self.state
    }

    pub fn position_m(&self) -> f64 {
        self.position_m
    }

    pub fn elapsed_s(&self) -> f64 {
        self.elapsed_s
    }

    pub fn wall_s(&self) -> f64 {
        self.wall_s
    }

    pub fn total_distance_m(&self) -> f64 {
        self.profile.total_distance_m
    }

    /// The grade currently being sent.
    pub fn grade_sent_pct(&self) -> f64 {
        self.grade_sent_pct
    }

    /// Start (or resume) the ride — the position stays where it is.
    ///
    /// From `Finished` that means the ride is standing on the last metre of the
    /// route, so the very next tick ends it again. A **new** ride on the same
    /// route is [`Self::restart`].
    pub fn start(&mut self) {
        self.state = RideState::Running;
    }

    /// Start a new ride on the same route: everything but the profile goes back
    /// to zero.
    ///
    /// `start` only resumes, and from the end of the route resuming is over
    /// before it began — the ride finishes on the first tick, which the rider
    /// sees as a map that flashes up and is gone again. A second ride on the same
    /// route is a normal thing to do, so it gets a real reset: position, clocks,
    /// the ramped grade and both send timers.
    pub fn restart(&mut self) {
        self.state = RideState::Running;
        self.position_m = 0.0;
        self.wall_s = 0.0;
        self.elapsed_s = 0.0;
        self.grade_sent_pct = 0.0;
        self.since_sample = 0.0;
        self.since_grade = 0.0;
    }

    pub fn pause(&mut self) {
        if self.state == RideState::Running {
            self.state = RideState::Paused;
        }
    }

    pub fn resume(&mut self) {
        if self.state == RideState::Paused {
            self.state = RideState::Running;
        }
    }

    /// End the ride; the position stays where it stopped.
    pub fn finish(&mut self) {
        self.state = RideState::Finished;
    }

    /// Advance the ride by `dt` seconds with the trainer's current inputs.
    ///
    /// Position is the integral of the **trainer's** speed (the requirement's
    /// decision: taking the trainer's speed keeps the display and the trainer's
    /// resistance from drifting apart). The slope is looked up by binary search
    /// and moved towards its target at the ramp rate, so the trainer is not
    /// jerked at every raster edge.
    pub fn tick(&mut self, dt: f64, inputs: Inputs) -> Tick {
        if self.state != RideState::Running || dt <= 0.0 {
            return Tick {
                grade: None,
                sample: None,
            };
        }
        let dt = dt.min(1.0); // a stalled frame must not teleport the ride
        self.wall_s += dt;

        let speed_kmh = inputs.speed_kmh.max(0.0);
        let autopaused = speed_kmh < self.autopause_kmh
            && inputs.power_w.unwrap_or(0) as f64 <= self.autopause_watts;

        if !autopaused {
            self.position_m += speed_kmh / 3.6 * dt;
            self.elapsed_s += dt;
        }

        // Where are we, and how steep is it there?
        let reading = self.profile.at_distance(self.position_m);
        let real_gradient_pct = reading.map(|r| r.gradient_pct).unwrap_or(0.0);
        let target_pct = self.resistance.sent_pct(real_gradient_pct);

        // Ramp the sent grade towards the target.
        let max_step = self.ramp_pct_per_s * dt;
        let delta = (target_pct - self.grade_sent_pct).clamp(-max_step, max_step);
        self.grade_sent_pct += delta;

        // Send the grade at the configured rate.
        self.since_grade += dt;
        let mut grade = None;
        if self.since_grade >= 1.0 / self.grade_send_hz {
            self.since_grade = 0.0;
            grade = Some(self.grade_sent_pct);
        }

        // Record a sample at 1 Hz.
        self.since_sample += dt;
        let mut sample = None;
        if self.since_sample >= 1.0 {
            self.since_sample -= 1.0;
            sample = Some(self.sample(&inputs, real_gradient_pct, autopaused));
        }

        // Finished when the end of the route is reached.
        if self.position_m >= self.profile.total_distance_m {
            self.state = RideState::Finished;
            // Make sure the very last position is recorded even if the 1 Hz
            // boundary did not fall on it.
            if sample.is_none() {
                sample = Some(self.sample(&inputs, real_gradient_pct, autopaused));
            }
        }

        Tick { grade, sample }
    }

    fn sample(&self, inputs: &Inputs, real_gradient_pct: f64, paused: bool) -> Sample {
        let reading = self.profile.at_distance(self.position_m);
        let (lat, lon, elevation_m) = if self.record_gps {
            match reading {
                Some(r) => (Some(r.latlon.lat), Some(r.latlon.lon), Some(r.elevation_m)),
                None => (None, None, None),
            }
        } else {
            (None, None, None)
        };
        Sample {
            wall_s: self.wall_s,
            elapsed_s: self.elapsed_s,
            distance_m: self.position_m,
            lat,
            lon,
            elevation_m,
            gradient_real_pct: real_gradient_pct,
            gradient_ridden_pct: self.grade_sent_pct,
            speed_kmh: inputs.speed_kmh.max(0.0),
            power_w: inputs.power_w,
            cadence_rpm: inputs.cadence_rpm,
            heart_rate_bpm: inputs.heart_rate_bpm,
            paused,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Profile as ProfileConfig;
    use crate::geo::LatLon;
    use crate::route::{Point, Route};

    /// A route with `flat` flat points then `up` points climbing at `slope_pct`,
    /// all `step_m` apart, then a flat run to the end.
    fn ramp_route(flat: usize, up: usize, tail: usize, slope_pct: f64, step_m: f64) -> Route {
        fn point(along: f64, ele: f64) -> Point {
            Point {
                latlon: LatLon::new(48.0 + along / 111_195.0, 11.0),
                ele: Some(ele),
                time: None,
            }
        }
        let mut points: Vec<Point> = Vec::new();
        let mut ele = 500.0;
        let mut along = 0.0;
        for _ in 0..flat {
            points.push(point(along, ele));
            along += step_m;
        }
        for _ in 0..up {
            points.push(point(along, ele));
            ele += step_m * slope_pct / 100.0;
            along += step_m;
        }
        for _ in 0..tail {
            points.push(point(along, ele));
            along += step_m;
        }
        Route {
            name: Some("ramp".into()),
            segments: vec![points],
        }
    }

    fn engine(route: &Route, difficulty: f64) -> RideEngine {
        let profile = ElevationProfile::from_route(route, &ProfileConfig::default());
        RideEngine::new(
            profile,
            &RideConfig::default(),
            Resistance::of(difficulty),
            true,
        )
    }

    fn inputs(speed_kmh: f64) -> Inputs {
        Inputs {
            speed_kmh,
            power_w: Some(200),
            cadence_rpm: Some(85.0),
            heart_rate_bpm: Some(140),
        }
    }

    #[test]
    fn position_is_the_integral_of_the_trainer_speed() {
        // 36 km/h = 10 m/s; ten 1 s ticks -> 100 m.
        let route = ramp_route(0, 100, 0, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        for _ in 0..10 {
            engine.tick(1.0, inputs(36.0));
        }
        assert!(
            (engine.position_m() - 100.0).abs() < 1e-6,
            "position = {}",
            engine.position_m()
        );
        assert!((engine.elapsed_s() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn the_grade_ramps_towards_the_target() {
        // A route that starts at 10 % from the very first metre.
        let route = ramp_route(0, 100, 0, 10.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        // First tick: the grade has only moved by the ramp step (0.5 %/s).
        let first = engine.tick(1.0, inputs(20.0));
        assert_eq!(first.grade, Some(0.5));
        // After many ticks it must have reached the ~10 % target.
        for _ in 0..40 {
            engine.tick(1.0, inputs(20.0));
        }
        assert!(
            (engine.grade_sent_pct() - 10.0).abs() < 0.6,
            "sent grade = {}",
            engine.grade_sent_pct()
        );
    }

    #[test]
    fn difficulty_scales_the_sent_grade_not_the_route() {
        let route = ramp_route(0, 100, 0, 10.0, 10.0);
        let mut half = engine(&route, 0.5);
        half.start();
        for _ in 0..60 {
            half.tick(1.0, inputs(20.0));
        }
        assert!(
            (half.grade_sent_pct() - 5.0).abs() < 0.3,
            "half difficulty sent {}",
            half.grade_sent_pct()
        );
    }

    /// The surface's resistance is a **constant** on top of the route's gradient: it
    /// costs the same on the flat and on a descent, which is what rolling resistance
    /// does and what the difference between a street tyre and a knobbly is.
    #[test]
    fn the_surface_adds_a_constant_resistance_on_top_of_the_route() {
        // A flat route: no gradient at all, so everything sent is the surface.
        let flat = ramp_route(0, 0, 20, 0.0, 10.0);
        let profile = ElevationProfile::from_route(&flat, &ProfileConfig::default());
        let gravel = Resistance {
            difficulty: 1.0,
            surface_pct: 100.0 * 0.012,
            gear_pct: 0.0,
        };
        // A gear is a constant gradient like the surface's, on top of everything else.
        let with_gear = Resistance {
            gear_pct: 1.5,
            ..gravel
        };
        assert!(
            (with_gear.sent_pct(5.0) - 7.7).abs() < 1e-9,
            "gear adds its own constant"
        );
        assert!(
            (gear_offset_pct(14, 11, 0.4) - 1.2).abs() < 1e-9,
            "up is harder"
        );
        assert!(
            (gear_offset_pct(9, 11, 0.4) + 0.8).abs() < 1e-9,
            "down is easier"
        );
        assert!(
            gear_offset_pct(11, 11, 0.4).abs() < 1e-9,
            "the starting gear is neutral"
        );
        assert!(
            gear_offset_pct(24, 11, 0.0).abs() < 1e-9,
            "0 per gear switches it off"
        );
        let mut engine = RideEngine::new(profile, &RideConfig::default(), gravel, true);
        engine.start();
        for _ in 0..60 {
            engine.tick(1.0, inputs(25.0));
        }
        assert!(
            (engine.grade_sent_pct() - 1.2).abs() < 0.05,
            "a flat route with a gravel surface sends {}",
            engine.grade_sent_pct()
        );

        // And on a climb it is the sum, not a replacement: 5 % at difficulty 1.0 plus
        // the surface's 1.2 %.
        assert!((gravel.sent_pct(5.0) - 6.2).abs() < 1e-9);
        assert!((Resistance::of(0.5).sent_pct(10.0) - 5.0).abs() < 1e-9);
        assert!((Resistance::NONE.sent_pct(-3.0) + 3.0).abs() < 1e-9);
    }

    /// Tuning the resistance mid-ride moves the grade towards the new target (at the ramp
    /// rate, so the rider feels it rather than being kicked by it).
    #[test]
    fn a_resistance_set_mid_ride_reaches_the_trainer() {
        let flat = ramp_route(0, 0, 20, 0.0, 10.0);
        let profile = ElevationProfile::from_route(&flat, &ProfileConfig::default());
        let mut engine = RideEngine::new(profile, &RideConfig::default(), Resistance::NONE, true);
        engine.start();
        for _ in 0..5 {
            engine.tick(1.0, inputs(25.0));
        }
        assert_eq!(engine.grade_sent_pct(), 0.0, "nothing on a flat route");

        engine.set_resistance(Resistance {
            difficulty: 1.0,
            surface_pct: 1.5,
            gear_pct: 0.0,
        });
        for _ in 0..60 {
            engine.tick(1.0, inputs(25.0));
        }
        assert!(
            (engine.grade_sent_pct() - 1.5).abs() < 0.05,
            "the trainer is told {} %, expected 1.5",
            engine.grade_sent_pct()
        );
    }

    #[test]
    fn autopause_freezes_the_position() {
        let route = ramp_route(0, 100, 0, 5.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        engine.tick(1.0, inputs(30.0));
        let moved = engine.position_m();
        assert!(moved > 0.0);
        // Standing still: below the 3 km/h threshold, no power.
        let idle = Inputs {
            speed_kmh: 0.5,
            power_w: Some(0),
            cadence_rpm: None,
            heart_rate_bpm: None,
        };
        let tick = engine.tick(1.0, idle);
        assert_eq!(
            engine.position_m(),
            moved,
            "the position must freeze while auto-paused"
        );
        assert!(tick.sample.unwrap().paused);
    }

    #[test]
    fn samples_come_at_one_hertz() {
        let route = ramp_route(0, 200, 0, 4.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        let mut samples = 0;
        // Tick twice per second for 5 s -> 10 ticks, ~5 samples.
        for _ in 0..10 {
            if engine.tick(0.5, inputs(25.0)).sample.is_some() {
                samples += 1;
            }
        }
        assert_eq!(samples, 5, "expected 5 samples, got {samples}");
    }

    #[test]
    fn the_ride_finishes_at_the_end_of_the_route() {
        // 20 points, 10 m apart -> 190 m total.
        let route = ramp_route(0, 0, 20, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        let total = engine.total_distance_m();
        assert!((total - 190.0).abs() < 1.0, "total = {total}");
        for _ in 0..100 {
            engine.tick(1.0, inputs(36.0)); // 10 m/s
        }
        assert_eq!(engine.state(), RideState::Finished);
        assert!(engine.position_m() >= total);
    }

    /// A second ride on the same route. `start` from the end of the route is over
    /// before it began — the rider saw the map flash up and vanish again — so the
    /// engine has to be restarted for real.
    #[test]
    fn restarting_a_finished_ride_starts_the_route_over() {
        let route = ramp_route(0, 40, 0, 10.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        for _ in 0..80 {
            engine.tick(1.0, inputs(30.0));
        }
        assert_eq!(
            engine.state(),
            RideState::Finished,
            "the ride must have run to the end first"
        );

        engine.restart();
        assert_eq!(engine.state(), RideState::Running);
        assert_eq!(engine.position_m(), 0.0);
        assert_eq!(engine.elapsed_s(), 0.0);
        assert_eq!(engine.grade_sent_pct(), 0.0);

        let tick = engine.tick(1.0, inputs(30.0));
        assert_eq!(
            engine.state(),
            RideState::Running,
            "the new ride must not be over on its first tick"
        );
        assert!(engine.position_m() > 0.0, "it moves again");
        assert!(tick.sample.is_some(), "and it records again");
    }

    #[test]
    fn a_paused_engine_does_not_move() {
        let route = ramp_route(0, 100, 0, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        engine.tick(1.0, inputs(30.0));
        engine.pause();
        let before = engine.position_m();
        let tick = engine.tick(1.0, inputs(30.0));
        assert_eq!(engine.position_m(), before);
        assert!(tick.sample.is_none());
        assert!(tick.grade.is_none());
        engine.resume();
        engine.tick(1.0, inputs(30.0));
        assert!(engine.position_m() > before);
    }

    #[test]
    fn gps_can_be_switched_off() {
        let route = ramp_route(0, 100, 0, 3.0, 10.0);
        let profile = ElevationProfile::from_route(&route, &ProfileConfig::default());
        let mut engine =
            RideEngine::new(profile, &RideConfig::default(), Resistance::of(1.0), false);
        engine.start();
        let tick = engine.tick(1.0, inputs(25.0));
        let sample = tick.sample.expect("a sample");
        assert_eq!(sample.lat, None);
        assert_eq!(sample.lon, None);
        assert_eq!(sample.elevation_m, None);
    }
}
