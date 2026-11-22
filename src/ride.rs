//! The ride engine: it turns the trainer's reported speed into a position on
//! the route, looks the slope up there and hands the grade back to be sent.
//!
//! **A route is one of two things a ride can be driven by.** The other is an `.erg` workout
//! ([`Drive::Erg`]): a power prescribed over time, which the trainer is asked to hold rather than a slope.
//! An ERG ride has no road under it — the flat line the engine walks is a formality that gives the sample
//! its coordinates — so its gradient is always nothing, it ends on the workout's clock instead of at the
//! end of a distance, and the speed is still integrated from the rider's own watts by the same physics.
//! Everything else about it is a ride like any other: the same sampling, the same recording, the same
//! views.
//!
//! Everything here is a pure state machine over `tick(dt, inputs)`: no clock, no
//! Bluetooth, no I/O. That is what makes the engine testable and replayable —
//! the same code runs against a recorded JSONL of trainer frames (M0) and
//! against the live device.

use serde::{Deserialize, Serialize};

use crate::config::Ride as RideConfig;
use crate::erg::ErgWorkout;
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
    /// The speed the ride is **ridden** at: integrated from the rider's power (see [`Physics`]), or the
    /// trainer's own when there is no power to compute from.
    pub speed_kmh: f64,
    /// What the trainer reported at the same moment. Kept because it is the evidence: metres per crank turn
    /// stayed at ~7.1 at every gradient, which is why the ridden speed is computed at all. `0` in journals
    /// written before this field existed.
    #[serde(default)]
    pub trainer_speed_kmh: f64,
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

/// What drives the ride: the route under the wheels, or a power prescribed over time.
///
/// The two are not two settings of one thing — they are two different questions put to the trainer. A route
/// asks it for a **slope** and the rider's watts are his own; a workout asks it for a **power to hold**, and
/// what he does with his legs is the trainer's business from then on. Everything the app does downstream —
/// speed, distance, the recording, the views — is the same either way, which is why this is one field of the
/// engine and not a second engine.
#[derive(Debug, Clone, PartialEq)]
pub enum Drive {
    /// A route: the gradient at the position is looked up, scaled and sent.
    Route,
    /// An `.erg` workout: the load to hold, read off the workout's own clock. The route under the wheels is
    /// flat, so nothing is prescribed as a slope and the grade sent stays at zero.
    Erg(ErgWorkout),
}

/// What one tick produced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tick {
    /// A grade to send to the trainer (already difficulty-scaled and ramped),
    /// emitted at the configured send rate.
    pub grade: Option<f64>,
    /// A power to ask the trainer to hold (FTMS `0x05`), emitted at the same cadence — `Some` only while an
    /// [`Drive::Erg`] workout is driving the ride, and only when it is worth saying (see [`RideEngine::tick`]).
    pub target_w: Option<i16>,
    /// A sample to record, emitted at 1 Hz.
    pub sample: Option<Sample>,
}

/// The physics of the ride: what the **speed** is computed from, because the trainer's own is unusable for it.
///
/// The KICKR's reported speed is **slope-blind**: metres per crank turn (`speed_kmh / cadence_rpm`) stayed at
/// ~7.1 over every gear and both shifting paths, on the flat and at 8 % with the same cadence (measured
/// 2026-10-31 on the rider's own journals). So "uphill 6 km/h, downhill 40" cannot come out of it. The speed
/// is integrated here instead, from what the rider actually pushes:
///
/// ```text
/// m·dv/dt = P·η/v − m·g·sin α − ½·ρ·CdA·v²
/// ```
///
/// **No rolling resistance of its own.** The surface is already in the gradient the trainer is sent (the app
/// sends its Crr out as an equivalent gradient), so the rider's watts are being pushed against a resistance
/// that includes it; charging Crr a second time here made the same ride 2–9 km/h slower than the rider rides
/// it (measured against his own Falkenstein journal: without it ø 22.1 km/h, uphill 6.8, downhill 42.5 — with
/// his numbers 21 / 6.5 / 40).
///
/// The constants are physical, not configurable: a barometer is not what a ride needs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics {
    /// The rider plus the bike, kg.
    pub mass_kg: f64,
    /// CdA in m².
    pub cda_m2: f64,
    /// The cap on the coasting speed downhill, km/h; `0` leaves the model to its terminal speed.
    pub max_descent_kmh: f64,
}

/// Air density at 15 °C and sea level, kg/m³.
pub const AIR_DENSITY: f64 = 1.225;
/// What arrives at the wheel out of what the trainer measures at the cranks.
pub const DRIVE_EFFICIENCY: f64 = 0.97;
/// m/s².
pub const GRAVITY: f64 = 9.80665;
/// Below this speed the `P/v` term is meaningless — a standstill divides by nothing — so a crawling pace
/// stands in. The first second of a ride is the one place the model is approximate.
const CREEP_MPS: f64 = 1.0;

/// How big a change in the prescribed load is worth sending **between** two regular sends: a step in an
/// `.erg` file is meant to land on the instant it is written for, and waiting a send interval for it would
/// turn every interval start into a short ramp.
const STEP_SEND_W: i16 = 5;

/// Where the search for a balance speed gives up, in m/s (72 km/h): past it the drag has long since won.
const STEADY_MOST_MPS: f64 = 20.0;
/// How many halvings that search takes — 40 on a 0.1-to-20 m/s bracket lands within a micrometre a second,
/// which is far past what a speed on a screen can show.
const BALANCE_STEPS: usize = 40;

impl Default for Physics {
    /// A rider of 80 kg on a 9 kg bike in the hoods: what a config that has not been tuned means.
    fn default() -> Self {
        Self {
            mass_kg: 89.0,
            cda_m2: 0.40,
            max_descent_kmh: 55.0,
        }
    }
}

impl Physics {
    /// The speed after `dt` seconds at `power_w` on a slope of `gradient_pct`, starting from `speed_mps`.
    ///
    /// The equation is integrated rather than solved for its steady state, because a load that changes at
    /// every raster edge has no steady state: the mass is what makes a rise in power take a moment, and what
    /// lets a descent roll on after the rider stops pushing.
    pub fn step(&self, speed_mps: f64, power_w: f64, gradient_pct: f64, dt: f64) -> f64 {
        if dt <= 0.0 || self.mass_kg <= 0.0 || !self.mass_kg.is_finite() {
            return speed_mps;
        }
        let alpha = (gradient_pct / 100.0).atan();
        let slope = self.mass_kg * GRAVITY * alpha.sin();
        let drag = 0.5 * AIR_DENSITY * self.cda_m2 * speed_mps * speed_mps;
        let push = power_w.max(0.0) * DRIVE_EFFICIENCY / speed_mps.max(CREEP_MPS);
        let next = (speed_mps + (push - slope - drag) / self.mass_kg * dt).max(0.0);
        if self.max_descent_kmh > 0.0 {
            next.min(self.max_descent_kmh / 3.6)
        } else {
            next
        }
    }

    /// The speed a rider **settles at**, in m/s, holding `power_w` on a slope of `gradient_pct`: the balance
    /// point of the same equation [`Physics::step`] integrates, `P·η/v = m·g·sin α + ½·ρ·CdA·v²`.
    ///
    /// Solved by halving rather than by the closed form: the equation is a cubic, and a
    /// [`BALANCE_STEPS`]-step bisection on a function that only ever crosses zero once is both shorter to
    /// read and impossible to get wrong. What it is used for is the **length of the line under an `.erg`
    /// ride**: a workout has a clock and no distance, so its distance has to be guessed from the load it
    /// asks for, and this is the same model that will then decide the ridden speed — the guess and the ride
    /// can therefore not come from two different physics.
    pub fn steady_speed_mps(&self, power_w: f64, gradient_pct: f64) -> f64 {
        if power_w <= 0.0 || self.mass_kg <= 0.0 || !self.mass_kg.is_finite() {
            return 0.0;
        }
        let alpha = (gradient_pct / 100.0).atan();
        let slope = self.mass_kg * GRAVITY * alpha.sin();
        // Positive while the rider has power to spare at that speed, negative once the resistance wins: it
        // crosses zero exactly once, because `P/v` only falls and the drag only rises.
        let residual = |v: f64| {
            power_w * DRIVE_EFFICIENCY / v.max(CREEP_MPS)
                - slope
                - 0.5 * AIR_DENSITY * self.cda_m2 * v * v
        };
        let (mut low, mut high) = (CREEP_MPS, STEADY_MOST_MPS);
        if residual(low) <= 0.0 {
            return low;
        }
        if residual(high) > 0.0 {
            return high;
        }
        for _ in 0..BALANCE_STEPS {
            let middle = (low + high) / 2.0;
            if residual(middle) > 0.0 {
                low = middle;
            } else {
                high = middle;
            }
        }
        (low + high) / 2.0
    }
}

/// The ride engine.
pub struct RideEngine {
    profile: ElevationProfile,
    resistance: Resistance,
    physics: Physics,
    ramp_pct_per_s: f64,
    autopause_kmh: f64,
    autopause_watts: f64,
    grade_send_hz: f64,
    record_gps: bool,
    /// What is driving the ride: the route, or a workout's prescribed power.
    drive: Drive,

    state: RideState,
    position_m: f64,
    /// The ridden speed in m/s — the state the physics integrates, and what the next tick starts from.
    speed_mps: f64,
    wall_s: f64,
    elapsed_s: f64,
    /// The grade currently sent, moved towards the target at the ramp rate.
    grade_sent_pct: f64,
    /// The power last asked of the trainer, so an unchanged load is not re-sent every frame.
    target_sent_w: Option<i16>,
    since_sample: f64,
    since_grade: f64,
}

impl RideEngine {
    /// Build an engine for a finished profile.
    pub fn new(
        profile: ElevationProfile,
        cfg: &RideConfig,
        resistance: Resistance,
        physics: Physics,
        record_gps: bool,
    ) -> Self {
        Self {
            profile,
            resistance,
            physics,
            ramp_pct_per_s: cfg.grade_ramp_pct_per_s,
            autopause_kmh: cfg.autopause_kmh,
            autopause_watts: cfg.autopause_watts,
            grade_send_hz: cfg.grade_send_hz.max(0.1),
            record_gps,
            drive: Drive::Route,
            state: RideState::Idle,
            position_m: 0.0,
            speed_mps: 0.0,
            wall_s: 0.0,
            elapsed_s: 0.0,
            grade_sent_pct: 0.0,
            target_sent_w: None,
            since_sample: 0.0,
            since_grade: 0.0,
        }
    }

    /// Ride an `.erg` workout instead of a route: the trainer is asked to hold the prescribed power, the
    /// grade sent is nothing, and the ride ends on the workout's own clock.
    ///
    /// Set before the ride starts. The route the engine still walks is a formality — an ERG workout has no
    /// length — so what it is filled with cannot matter: a flat line gives the sample its (placeholder)
    /// coordinates and the physics its (zero) slope, and nothing else reads it.
    pub fn set_erg(&mut self, workout: ErgWorkout) {
        self.drive = Drive::Erg(workout);
    }

    /// The workout driving this ride, when one is.
    pub fn erg(&self) -> Option<&ErgWorkout> {
        match &self.drive {
            Drive::Route => None,
            Drive::Erg(workout) => Some(workout),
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

    /// The speed the ride is being **ridden** at, km/h — the one [`Physics`] integrates, and the one every
    /// screen shows. The trainer's own is slope-blind; it travels with each sample as `trainer_speed_kmh`.
    pub fn speed_kmh(&self) -> f64 {
        self.speed_mps * 3.6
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
        self.speed_mps = 0.0;
        self.wall_s = 0.0;
        self.elapsed_s = 0.0;
        self.grade_sent_pct = 0.0;
        self.target_sent_w = None;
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
    /// The order matters and is the one the world has: the grade is **sent** first, the speed is what the
    /// rider's power buys **against that grade** ([`Physics`]), and the position is that speed over the step.
    /// The slope is looked up by binary search and moved towards its target at the ramp rate, so the trainer
    /// is not jerked at every raster edge.
    pub fn tick(&mut self, dt: f64, inputs: Inputs) -> Tick {
        if self.state != RideState::Running || dt <= 0.0 {
            return Tick {
                grade: None,
                target_w: None,
                sample: None,
            };
        }
        let dt = dt.min(1.0); // a stalled frame must not teleport the ride
        self.wall_s += dt;

        // Where are we, and how steep is it there?
        let reading = self.profile.at_distance(self.position_m);
        let real_gradient_pct = reading.map(|r| r.gradient_pct).unwrap_or(0.0);
        // What is asked of the trainer. An `.erg` ride asks for a power instead of a slope, so nothing is
        // prescribed as a gradient and the ramp below has nothing to walk towards: the grade stays at zero,
        // which is also the slope the physics then uses for the speed.
        let target_pct = match &self.drive {
            Drive::Route => self.resistance.sent_pct(real_gradient_pct),
            Drive::Erg(_) => 0.0,
        };

        // Ramp the sent grade towards the target.
        let max_step = self.ramp_pct_per_s * dt;
        let delta = (target_pct - self.grade_sent_pct).clamp(-max_step, max_step);
        self.grade_sent_pct += delta;

        // The ridden speed. With power it is integrated from it — the trainer's own is slope-blind and cannot
        // tell a climb from a descent (see [`Physics`]) — and the gradient the trainer was just given is the
        // resistance the watts are pushing against. Without power (a demo, a ride with only a strap) the
        // reported speed is the only one there is, and the physics state follows it so a later frame that
        // does have power does not jump.
        let trainer_speed_kmh = inputs.speed_kmh.max(0.0);
        let (speed_kmh, trainer_speed_kmh) = match inputs.power_w {
            Some(watts) => {
                self.speed_mps =
                    self.physics
                        .step(self.speed_mps, f64::from(watts), self.grade_sent_pct, dt);
                (self.speed_mps * 3.6, trainer_speed_kmh)
            }
            None => {
                self.speed_mps = trainer_speed_kmh / 3.6;
                (trainer_speed_kmh, 0.0)
            }
        };

        let autopaused = speed_kmh < self.autopause_kmh
            && inputs.power_w.unwrap_or(0) as f64 <= self.autopause_watts;

        if !autopaused {
            self.position_m += speed_kmh / 3.6 * dt;
            self.elapsed_s += dt;
        }

        // Send whatever drives the trainer, at the configured rate: the grade on a route ride, the power to
        // hold on an ERG one. Both are deduplicated — a load that has not changed is not worth a frame — and
        // on an ERG ride a **step** is sent at once even between two sends, because a step in the file is
        // meant to land on the instant: a ramp waits for the next send, a step does not.
        self.since_grade += dt;
        let due = self.since_grade >= 1.0 / self.grade_send_hz;
        let mut grade = None;
        let mut target_w = None;
        match &self.drive {
            Drive::Route => {
                if due {
                    self.since_grade = 0.0;
                    grade = Some(self.grade_sent_pct);
                }
            }
            Drive::Erg(workout) => {
                let wanted = workout
                    .target_w_at(self.elapsed_s)
                    .round()
                    .clamp(0.0, 2500.0) as i16;
                let to_send = match self.target_sent_w {
                    // Nothing has been asked for yet: the first load goes out with the ride's first tick,
                    // rather than a send interval into it.
                    None => true,
                    // A **step** in the file lands on its instant; a ramp waits for the next regular send.
                    Some(sent) => (due && sent != wanted) || (sent - wanted).abs() >= STEP_SEND_W,
                };
                if to_send {
                    self.since_grade = 0.0;
                    self.target_sent_w = Some(wanted);
                    target_w = Some(wanted);
                }
            }
        }

        // Record a sample at 1 Hz.
        self.since_sample += dt;
        let mut sample = None;
        if self.since_sample >= 1.0 {
            self.since_sample -= 1.0;
            sample = Some(self.sample(
                &inputs,
                real_gradient_pct,
                speed_kmh,
                trainer_speed_kmh,
                autopaused,
            ));
        }

        // Finished when the end of the route is reached — or, on an ERG ride, when the workout's own clock
        // has run out. A workout prescribes time and watts and has no length; the line under it is a
        // formality, and ending on it would cut a session short for a rider who is simply fast.
        let at_the_end = match &self.drive {
            Drive::Route => self.position_m >= self.profile.total_distance_m,
            Drive::Erg(workout) => self.elapsed_s >= workout.duration_s(),
        };
        if at_the_end {
            self.state = RideState::Finished;
            // Make sure the very last position is recorded even if the 1 Hz
            // boundary did not fall on it.
            if sample.is_none() {
                sample = Some(self.sample(
                    &inputs,
                    real_gradient_pct,
                    speed_kmh,
                    trainer_speed_kmh,
                    autopaused,
                ));
            }
        }

        Tick {
            grade,
            target_w,
            sample,
        }
    }

    /// The load the workout driving this ride asks for **now**, in watts — `None` on a route ride.
    ///
    /// The same lookup the send uses, deliberately: what a screen shows as the target is what the trainer
    /// was told, and there is no second answer to disagree with it.
    pub fn target_w(&self) -> Option<f64> {
        self.erg()
            .map(|workout| workout.target_w_at(self.elapsed_s))
    }

    /// Forget that the current load was sent, so the next tick asks for it again.
    ///
    /// For the one case the engine cannot see: the trainer is not ready to be told yet (the FTMS handshake
    /// takes a few seconds, and an interval can begin inside them). The app calls this when the session
    /// refused the write, and the load goes out as soon as the trainer takes control.
    pub fn hold_target_back(&mut self) {
        self.target_sent_w = None;
    }

    fn sample(
        &self,
        inputs: &Inputs,
        real_gradient_pct: f64,
        speed_kmh: f64,
        trainer_speed_kmh: f64,
        paused: bool,
    ) -> Sample {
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
            speed_kmh,
            trainer_speed_kmh,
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
            Physics::default(),
            true,
        )
    }

    /// The trainer's own speed, with no power to compute one from — the fallback path.
    fn without_power(speed_kmh: f64) -> Inputs {
        Inputs {
            speed_kmh,
            power_w: None,
            cadence_rpm: None,
            heart_rate_bpm: None,
        }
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
    fn position_is_the_integral_of_the_ridden_speed() {
        // Without power there is nothing to compute a speed from, so the reported one is the ridden one:
        // 36 km/h = 10 m/s; ten 1 s ticks -> 100 m.
        let route = ramp_route(0, 100, 0, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        for _ in 0..10 {
            engine.tick(1.0, without_power(36.0));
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
        let mut engine = RideEngine::new(
            profile,
            &RideConfig::default(),
            gravel,
            Physics::default(),
            true,
        );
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
        let mut engine = RideEngine::new(
            profile,
            &RideConfig::default(),
            Resistance::NONE,
            Physics::default(),
            true,
        );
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
        for _ in 0..10 {
            engine.tick(1.0, inputs(30.0));
        }
        let moved = engine.position_m();
        assert!(moved > 0.0, "the ride moved");

        // Legs off on a climb: the bike runs out of speed, and only then does the ride pause — a rider who
        // stops pedalling on the flat coasts, which is a thing the physics gets to say now.
        let idle = Inputs {
            speed_kmh: 0.0,
            power_w: Some(0),
            cadence_rpm: Some(0.0),
            heart_rate_bpm: None,
        };
        let mut tick = engine.tick(1.0, idle);
        for _ in 0..20 {
            tick = engine.tick(1.0, idle);
        }
        assert!(
            tick.sample.is_some_and(|sample| sample.paused),
            "the ride has to pause once it stands"
        );
        let frozen = engine.position_m();
        assert!(
            frozen > moved,
            "it coasted up the climb before it stopped: {frozen} against {moved}"
        );
        let _ = engine.tick(1.0, idle);
        assert_eq!(
            engine.position_m(),
            frozen,
            "the position must freeze while auto-paused"
        );
    }

    /// The ridden speed comes from the **power**, not from what the trainer reports — the trainer's is
    /// slope-blind, and both numbers end up in the journal so the difference stays visible.
    #[test]
    fn the_speed_is_computed_from_the_power_and_not_taken_from_the_trainer() {
        let route = ramp_route(0, 200, 0, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        let mut last = None;
        for _ in 0..30 {
            last = engine.tick(1.0, inputs(15.0)).sample;
        }
        let sample = last.expect("a sample a second");
        assert!(
            sample.speed_kmh > 25.0,
            "200 W on the flat is more than the 15 km/h the trainer claims: {}",
            sample.speed_kmh
        );
        assert_eq!(
            sample.trainer_speed_kmh, 15.0,
            "and what the trainer said is recorded beside it"
        );
    }

    /// The same power up a climb is slower than on the flat, and a descent is faster — the whole point of
    /// computing the speed instead of reading it.
    #[test]
    fn a_climb_is_slower_and_a_descent_is_faster_at_the_same_power() {
        let speed_on = |slope_pct: f64| {
            let route = ramp_route(0, 400, 0, slope_pct, 10.0);
            let mut engine = engine(&route, 1.0);
            engine.start();
            let mut last = None;
            for _ in 0..60 {
                last = engine.tick(1.0, inputs(15.0)).sample;
            }
            last.expect("a sample a second").speed_kmh
        };
        let (up, flat, down) = (speed_on(6.0), speed_on(0.0), speed_on(-6.0));
        assert!(
            up < flat && flat < down,
            "6 % up {up:.1}, flat {flat:.1}, 6 % down {down:.1} km/h"
        );
        // And the climb is the one a rider recognises: ~200 W up 6 % is around 10 km/h, not 30.
        assert!(
            (5.0..15.0).contains(&up),
            "200 W up a 6 % climb: {up:.1} km/h"
        );
    }

    /// A descent stops at the configured cap: a rider brakes, and the model's own equilibrium would run to
    /// its terminal speed.
    #[test]
    fn a_descent_stops_at_the_configured_cap() {
        let steep = ramp_route(0, 600, 0, -8.0, 10.0);
        let profile = ElevationProfile::from_route(&steep, &ProfileConfig::default());
        let mut engine = RideEngine::new(
            profile,
            &RideConfig::default(),
            Resistance::of(1.0),
            Physics {
                mass_kg: 89.0,
                cda_m2: 0.40,
                max_descent_kmh: 55.0,
            },
            true,
        );
        engine.start();
        let mut fastest: f64 = 0.0;
        for _ in 0..120 {
            let idle = Inputs {
                speed_kmh: 0.0,
                power_w: Some(0),
                cadence_rpm: Some(0.0),
                heart_rate_bpm: None,
            };
            if let Some(sample) = engine.tick(1.0, idle).sample {
                fastest = fastest.max(sample.speed_kmh);
            }
        }
        assert!(
            (50.0..=55.0).contains(&fastest),
            "rolling down 8 %: {fastest:.1} km/h (the cap is 55)"
        );
    }

    /// Without power the reported speed is the ridden one — and then there is nothing to write beside it.
    #[test]
    fn without_power_the_reported_speed_is_the_ridden_one() {
        let route = ramp_route(0, 100, 0, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.start();
        let sample = engine
            .tick(1.0, without_power(21.0))
            .sample
            .expect("a sample a second");
        assert_eq!(sample.speed_kmh, 21.0);
        assert_eq!(sample.trainer_speed_kmh, 0.0);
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
            engine.tick(1.0, without_power(30.0));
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
        let mut engine = RideEngine::new(
            profile,
            &RideConfig::default(),
            Resistance::of(1.0),
            Physics::default(),
            false,
        );
        engine.start();
        let tick = engine.tick(1.0, inputs(25.0));
        let sample = tick.sample.expect("a sample");
        assert_eq!(sample.lat, None);
        assert_eq!(sample.lon, None);
        assert_eq!(sample.elevation_m, None);
    }

    /// A workout for the ERG tests, written the way a file writes one (minutes and watts).
    fn workout(file: &str) -> ErgWorkout {
        let text = format!(
            "[COURSE HEADER]\nMINUTES WATTS\n[END COURSE HEADER]\n[COURSE DATA]\n{file}[END COURSE DATA]\n"
        );
        crate::erg::parse(&text, None, None).expect("the test's own workout parses")
    }

    /// An ERG ride asks the trainer for a **power**, not a slope: its grade is nothing, the load comes off
    /// the workout's clock, and an unchanged load is not re-sent every second.
    #[test]
    fn an_erg_ride_asks_for_a_power_instead_of_a_slope() {
        let route = ramp_route(0, 100, 0, 4.0, 10.0); // a route with a climb on it, and it is ignored
        let mut engine = engine(&route, 1.0);
        engine.set_erg(workout("0.0 200\n2.0 200\n"));
        engine.start();

        let first = engine.tick(1.0, inputs(30.0));
        assert_eq!(first.target_w, Some(200), "the workout's load is asked for");
        assert_eq!(first.grade, None, "and no slope is");
        assert_eq!(engine.grade_sent_pct(), 0.0, "an ERG ride rides flat");
        assert_eq!(
            engine.target_w(),
            Some(200.0),
            "and the screens read the same load"
        );

        let second = engine.tick(1.0, inputs(30.0));
        assert_eq!(second.grade, None);
        assert_eq!(
            second.target_w, None,
            "a load that has not changed is not re-sent"
        );
        assert!(second.sample.is_some(), "but the ride is recorded as usual");
    }

    /// A **step** in the workout lands on the instant it is written for: waiting for the next regular send
    /// (a second, here) would turn every interval start into a short ramp.
    #[test]
    fn a_step_in_the_workout_is_sent_at_once() {
        let route = ramp_route(0, 100, 0, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        // 200 W up to half a minute, then a step to 300 W for a minute: two marks on the same minute.
        engine.set_erg(workout("0.0 200\n0.5 200\n0.5 300\n1.5 300\n"));
        engine.start();

        let mut first_300 = None;
        for _ in 0..320 {
            let tick = engine.tick(0.1, inputs(30.0));
            if tick.target_w == Some(300) && first_300.is_none() {
                first_300 = Some(engine.elapsed_s());
            }
        }
        let at = first_300.expect("the step is sent");
        assert!(
            (30.0..=30.5).contains(&at),
            "a step landing at 30.0 s is sent with it, not up to a send interval later: {at} s"
        );
    }

    /// An ERG ride ends on the workout's **clock**, not at the end of the line under it: the line is a
    /// formality, and a rider who is quick must not have his session cut short by it.
    #[test]
    fn an_erg_ride_ends_on_the_workouts_own_clock() {
        // A hundred metres of road under a five-minute workout: a route ride would be over in seconds.
        let route = ramp_route(0, 10, 0, 0.0, 10.0);
        let mut engine = engine(&route, 1.0);
        engine.set_erg(workout("0.0 250\n5.0 250\n"));
        engine.start();

        for _ in 0..120 {
            engine.tick(1.0, inputs(35.0));
        }
        assert_eq!(engine.state(), RideState::Running, "two minutes of five");
        assert!(
            engine.position_m() > 100.0,
            "and the distance is ridden all the same: {} m",
            engine.position_m()
        );

        for _ in 0..180 {
            engine.tick(1.0, inputs(35.0));
        }
        assert_eq!(engine.state(), RideState::Finished, "five minutes of five");
        assert!(
            (engine.elapsed_s() - 300.0).abs() < 1.0,
            "on the workout's own clock: {}",
            engine.elapsed_s()
        );
    }
}
