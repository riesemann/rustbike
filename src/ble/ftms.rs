//! Decoders for the Fitness Machine Service (`0x1826`).
//!
//! Pure functions over `&[u8]` — no Bluetooth types — so every byte layout can
//! be tested against hand-built packets. The field order follows the FTMS
//! specification: a little-endian flags word, then exactly the fields whose bit
//! is set, in bit order. A truncated frame is an error, never a guess.

/// A frame that does not match its own flags word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("frame truncated: needed {needed} bytes, got {got}")]
    Truncated { needed: usize, got: usize },
}

/// Indoor Bike Data (`0x2AD2`). Every field is optional because the flags word
/// decides what a frame carries; the trainer mixes its frame layouts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct IndoorBikeData {
    /// Instantaneous speed in km/h (wire unit 0.01 km/h).
    pub speed_kmh: Option<f64>,
    /// Average speed in km/h.
    pub avg_speed_kmh: Option<f64>,
    /// Instantaneous cadence in 1/min (wire unit 0.5).
    pub cadence_rpm: Option<f64>,
    /// Average cadence in 1/min.
    pub avg_cadence_rpm: Option<f64>,
    /// Total distance in metres.
    pub distance_m: Option<u32>,
    /// Resistance level (wire unit 0.1).
    pub resistance: Option<f64>,
    /// Instantaneous power in watts.
    pub power_w: Option<i16>,
    /// Average power in watts.
    pub avg_power_w: Option<i16>,
    /// Expended energy: total kcal, kcal/h, kcal.
    pub energy_kcal: Option<u16>,
    pub heart_rate_bpm: Option<u8>,
    pub elapsed_s: Option<u16>,
    pub remaining_s: Option<u16>,
}

// Indoor Bike Data flags.
//
// Bit 0 is *inverted* — the specification (and this trainer) use it as "More
// Data": a **clear** bit 0 means the Instantaneous Speed field is present, a set
// bit 0 means it is absent. Reading it like every other flag shifts every
// following field by two bytes. Observed on the device: flags 0x0044 carries
// speed + cadence + power (8 bytes), not cadence + power (6 bytes).
const MORE_DATA: u16 = 0x0001;
const AVG_SPEED: u16 = 0x0002;
const CADENCE: u16 = 0x0004;
const AVG_CADENCE: u16 = 0x0008;
const DISTANCE: u16 = 0x0010;
const RESISTANCE: u16 = 0x0020;
const POWER: u16 = 0x0040;
const AVG_POWER: u16 = 0x0080;
const ENERGY: u16 = 0x0100;
const HEART_RATE: u16 = 0x0200;
const ELAPSED: u16 = 0x0800;
const REMAINING: u16 = 0x1000;

/// Parse an Indoor Bike Data frame.
pub fn parse_indoor_bike_data(bytes: &[u8]) -> Result<IndoorBikeData, ParseError> {
    let mut r = Reader::new(bytes);
    let flags = r.u16()?;
    let mut d = IndoorBikeData::default();

    if flags & MORE_DATA == 0 {
        d.speed_kmh = Some(r.u16()? as f64 / 100.0);
    }
    if flags & AVG_SPEED != 0 {
        d.avg_speed_kmh = Some(r.u16()? as f64 / 100.0);
    }
    if flags & CADENCE != 0 {
        d.cadence_rpm = Some(r.u16()? as f64 / 2.0);
    }
    if flags & AVG_CADENCE != 0 {
        d.avg_cadence_rpm = Some(r.u16()? as f64 / 2.0);
    }
    if flags & DISTANCE != 0 {
        d.distance_m = Some(r.u24()?);
    }
    if flags & RESISTANCE != 0 {
        d.resistance = Some(r.i16()? as f64 / 10.0);
    }
    if flags & POWER != 0 {
        d.power_w = Some(r.i16()?);
    }
    if flags & AVG_POWER != 0 {
        d.avg_power_w = Some(r.i16()?);
    }
    if flags & ENERGY != 0 {
        let total = r.u16()?; // total energy, kcal
        let _per_hour = r.u16()?;
        let _per_minute = r.u8()?;
        d.energy_kcal = Some(total);
    }
    if flags & HEART_RATE != 0 {
        d.heart_rate_bpm = Some(r.u8()?);
    }
    if flags & ELAPSED != 0 {
        d.elapsed_s = Some(r.u16()?);
    }
    if flags & REMAINING != 0 {
        d.remaining_s = Some(r.u16()?);
    }
    Ok(d)
}

/// Fitness Machine Feature (`0x2ACC`): 4 bytes machine features, 4 bytes target
/// setting features. Kept as raw bit words plus a readable rendering, because
/// which controls the trainer accepts is exactly what has to be documented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FitnessMachineFeature {
    pub machine: u32,
    pub target_setting: u32,
}

impl FitnessMachineFeature {
    pub fn parse(bytes: &[u8]) -> Result<Self, ParseError> {
        if bytes.len() < 8 {
            return Err(ParseError::Truncated {
                needed: 8,
                got: bytes.len(),
            });
        }
        Ok(Self {
            machine: u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            target_setting: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]),
        })
    }

    /// Machine-side features the trainer reports (bit → name).
    pub fn machine_features(&self) -> Vec<&'static str> {
        const NAMES: [(u32, &str); 16] = [
            (0x0001, "average-speed"),
            (0x0002, "cadence"),
            (0x0004, "total-distance"),
            (0x0008, "inclination"),
            (0x0010, "elevation-gain"),
            (0x0020, "pace"),
            (0x0040, "step-count"),
            (0x0080, "resistance-level"),
            (0x0100, "stride-count"),
            (0x0200, "expended-energy"),
            (0x0400, "heart-rate-measurement"),
            (0x0800, "metabolic-equivalent"),
            (0x1000, "elapsed-time"),
            (0x2000, "remaining-time"),
            (0x4000, "power-measurement"),
            (0x8000, "force-on-belt"),
        ];
        bit_names(self.machine, &NAMES)
    }

    /// Target-setting features: the control points the trainer will accept.
    pub fn target_setting_features(&self) -> Vec<&'static str> {
        const NAMES: [(u32, &str); 17] = [
            (0x0001, "speed-target"),
            (0x0002, "inclination-target"),
            (0x0004, "resistance-target"),
            (0x0008, "power-target"),
            (0x0010, "heart-rate-target"),
            (0x0020, "expended-energy-target"),
            (0x0040, "step-number-target"),
            (0x0080, "stride-number-target"),
            (0x0100, "distance-target"),
            (0x0200, "training-time-target"),
            (0x0400, "two-heart-rate-zone-time-target"),
            (0x0800, "three-heart-rate-zone-time-target"),
            (0x1000, "five-heart-rate-zone-time-target"),
            (0x2000, "indoor-bike-simulation-parameters"),
            (0x4000, "wheel-circumference"),
            (0x8000, "spin-down-control"),
            (0x10000, "cadence-target"),
        ];
        bit_names(self.target_setting, &NAMES)
    }
}

fn bit_names(word: u32, names: &[(u32, &'static str)]) -> Vec<&'static str> {
    names
        .iter()
        .filter(|(bit, _)| word & bit != 0)
        .map(|(_, name)| *name)
        .collect()
}

/// A FTMS min/max/step triple (`0x2AD6`, `0x2AD8`, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupportedRange {
    pub min: u16,
    pub max: u16,
    pub increment: u16,
}

impl SupportedRange {
    pub fn parse(bytes: &[u8]) -> Result<Self, ParseError> {
        if bytes.len() < 6 {
            return Err(ParseError::Truncated {
                needed: 6,
                got: bytes.len(),
            });
        }
        Ok(Self {
            min: u16::from_le_bytes([bytes[0], bytes[1]]),
            max: u16::from_le_bytes([bytes[2], bytes[3]]),
            increment: u16::from_le_bytes([bytes[4], bytes[5]]),
        })
    }
}

/// Crank cadence from two consecutive Cycling Power frames: cumulative crank
/// revolutions plus the timestamp of the last crank event (1/1024 s).
///
/// Returns `None` when nothing moved or the counters did not advance, which is
/// the honest answer for a stationary trainer.
pub fn crank_cadence_rpm(prev: CrankEvent, cur: CrankEvent) -> Option<f64> {
    let revs = cur.revolutions.wrapping_sub(prev.revolutions);
    let ticks = cur.event_time_1024.wrapping_sub(prev.event_time_1024);
    if revs == 0 || ticks == 0 {
        return None;
    }
    let seconds = ticks as f64 / 1024.0;
    Some(revs as f64 / seconds * 60.0)
}

/// One crank-revolution sample (CPS "crank revolution data").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrankEvent {
    pub revolutions: u16,
    pub event_time_1024: u16,
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], ParseError> {
        let end = self.pos + n;
        if end > self.bytes.len() {
            return Err(ParseError::Truncated {
                needed: end,
                got: self.bytes.len(),
            });
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, ParseError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, ParseError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, ParseError> {
        let b = self.take(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn u24(&mut self) -> Result<u32, ParseError> {
        let b = self.take(3)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], 0]))
    }
}

// ------------------------------------------------------- Control Point --

/// The FTMS Control Point (`0x2AD9`) is write **and** indicate: a request is
/// written here and the trainer answers with an indication.
///
/// The mandatory handshake order (observed on the CORE 2): subscribe to the
/// indications first, then Request Control (`0x00`), then Start/Resume (`0x07`);
/// only then are the setting commands accepted. `Set Indoor Bike Simulation
/// Parameters` (`0x11`) is the one this app rides on: it carries the slope.
pub const OP_REQUEST_CONTROL: u8 = 0x00;
pub const OP_RESET: u8 = 0x01;
pub const OP_SET_TARGET_INCLINATION: u8 = 0x03;
pub const OP_SET_TARGET_RESISTANCE: u8 = 0x04;
pub const OP_SET_TARGET_POWER: u8 = 0x05;
pub const OP_START_RESUME: u8 = 0x07;
pub const OP_STOP_PAUSE: u8 = 0x08;
pub const OP_SET_SIMULATION_PARAMETERS: u8 = 0x11;

/// The first byte of a Control Point *response* indication.
pub const RESPONSE_CODE: u8 = 0x80;

/// `0x00` Request Control — always the first command of a session.
pub fn request_control() -> Vec<u8> {
    vec![OP_REQUEST_CONTROL]
}

/// `0x01` Reset.
pub fn reset() -> Vec<u8> {
    vec![OP_RESET]
}

/// `0x07` Start/Resume.
pub fn start_resume() -> Vec<u8> {
    vec![OP_START_RESUME]
}

/// The `0x08` Stop/Pause action byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopAction {
    Stop = 1,
    Pause = 2,
}

/// `0x08` Stop/Pause.
pub fn stop_pause(action: StopAction) -> Vec<u8> {
    vec![OP_STOP_PAUSE, action as u8]
}

/// Encode a grade in percent as the wire's sint16 of 0.01 % (4.5 % -> 450).
pub fn grade_wire(grade_pct: f64) -> i16 {
    (grade_pct * 100.0).round() as i16
}

/// `0x03` Set Target Inclination — the grade alone, in 0.01 %.
pub fn set_target_inclination(grade_pct: f64) -> Vec<u8> {
    let raw = grade_wire(grade_pct).to_le_bytes();
    vec![OP_SET_TARGET_INCLINATION, raw[0], raw[1]]
}

/// `0x05` Set Target Power (ERG) — watts.
pub fn set_target_power(watts: i16) -> Vec<u8> {
    let raw = watts.to_le_bytes();
    vec![OP_SET_TARGET_POWER, raw[0], raw[1]]
}

/// `0x11` Set Indoor Bike Simulation Parameters.
///
/// Layout: `[0x11, wind_lo, wind_hi, grade_lo, grade_hi, crr, cw]` with
/// `wind` = 0.001 m/s, `grade` = 0.01 %, `crr` = 0.0001, `cw` = 0.01 kg/m.
pub fn set_simulation_parameters(grade_pct: f64, wind_m_s: f64, crr: f64, cw: f64) -> Vec<u8> {
    let wind = ((wind_m_s / 0.001).round() as i16).to_le_bytes();
    let grade = grade_wire(grade_pct).to_le_bytes();
    let crr_u8 = (crr / 0.0001).round().clamp(0.0, 255.0) as u8;
    let cw_u8 = (cw / 0.01).round().clamp(0.0, 255.0) as u8;
    vec![
        OP_SET_SIMULATION_PARAMETERS,
        wind[0],
        wind[1],
        grade[0],
        grade[1],
        crr_u8,
        cw_u8,
    ]
}

/// A decoded Control Point response indication: `80 <request opcode> <result>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlPointResponse {
    pub request: u8,
    pub result: u8,
}

impl ControlPointResponse {
    pub fn succeeded(&self) -> bool {
        self.result == 0x01
    }

    pub fn result_name(&self) -> &'static str {
        result_name(self.result)
    }
}

/// Parse a Control Point response. `None` for a frame that is not one.
pub fn parse_control_point_response(bytes: &[u8]) -> Option<ControlPointResponse> {
    if bytes.len() < 3 || bytes[0] != RESPONSE_CODE {
        return None;
    }
    Some(ControlPointResponse {
        request: bytes[1],
        result: bytes[2],
    })
}

/// The FTMS result codes, as the specification names them.
pub fn result_name(result: u8) -> &'static str {
    match result {
        0x01 => "success",
        0x02 => "op code not supported",
        0x03 => "invalid parameter",
        0x04 => "operation failed",
        0x05 => "control not permitted",
        _ => "unknown result",
    }
}

#[cfg(test)]
mod control_point_tests {
    use super::*;

    #[test]
    fn control_point_request_bytes() {
        assert_eq!(request_control(), vec![0x00]);
        assert_eq!(reset(), vec![0x01]);
        assert_eq!(start_resume(), vec![0x07]);
        assert_eq!(stop_pause(StopAction::Stop), vec![0x08, 0x01]);
        assert_eq!(stop_pause(StopAction::Pause), vec![0x08, 0x02]);
    }

    #[test]
    fn simulation_parameters_carry_the_grade() {
        // 4.5 % -> 450 = 0x01C2, little-endian C2 01; the config defaults
        // (cf_wind 51, crr 40) come out as 0.51 kg/m and 0.004.
        let frame = set_simulation_parameters(4.5, 0.0, 0.004, 0.51);
        assert_eq!(frame, vec![0x11, 0x00, 0x00, 0xC2, 0x01, 40, 51]);
    }

    #[test]
    fn a_negative_grade_is_a_signed_wire_value() {
        // -3.2 % -> -320 -> 0xFEC0 little-endian C0 FE.
        let frame = set_simulation_parameters(-3.2, 0.0, 0.004, 0.51);
        assert_eq!(frame[3], 0xC0);
        assert_eq!(frame[4], 0xFE);
        assert_eq!(grade_wire(-3.2), -320);
        assert_eq!(grade_wire(0.0), 0);
        assert_eq!(grade_wire(16.0), 1600);
    }

    #[test]
    fn target_inclination_and_power() {
        assert_eq!(set_target_inclination(4.5), vec![0x03, 0xC2, 0x01]);
        assert_eq!(set_target_power(250), vec![0x05, 0xFA, 0x00]);
    }

    #[test]
    fn control_point_responses_parse() {
        let ok = parse_control_point_response(&[0x80, 0x00, 0x01]).unwrap();
        assert_eq!(
            ok,
            ControlPointResponse {
                request: OP_REQUEST_CONTROL,
                result: 0x01
            }
        );
        assert!(ok.succeeded());
        assert_eq!(ok.result_name(), "success");
        // A refusal is decoded, not swallowed.
        let bad = parse_control_point_response(&[0x80, 0x11, 0x03]).unwrap();
        assert!(!bad.succeeded());
        assert_eq!(bad.result_name(), "invalid parameter");
        // Not a response frame.
        assert!(parse_control_point_response(&[0x00]).is_none());
        assert!(parse_control_point_response(&[0x80, 0x00]).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x0044: speed + cadence + power, all zero.
    #[test]
    fn indoor_bike_data_as_captured_from_the_core_2() {
        let frame = [0x44, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        let d = parse_indoor_bike_data(&frame).unwrap();
        assert_eq!(d.speed_kmh, Some(0.0));
        assert_eq!(d.cadence_rpm, Some(0.0));
        assert_eq!(d.power_w, Some(0));
    }

    /// The frame as it really arrives *while riding*: `44 00` is the flag word,
    /// and the Total-Distance bit is **clear** — the trainer never sends a
    /// distance, which is why an app has to sum the speed itself. 24.72 km/h,
    /// 56 rpm, 57 W (captured during the pedal test, `docs/recon.md`).
    #[test]
    fn indoor_bike_data_while_riding_carries_no_distance() {
        let frame = [0x44, 0x00, 0xA8, 0x09, 0x70, 0x00, 0x39, 0x00];
        let d = parse_indoor_bike_data(&frame).unwrap();
        assert_eq!(d.speed_kmh, Some(24.72));
        assert_eq!(d.cadence_rpm, Some(56.0));
        assert_eq!(d.power_w, Some(57));
        assert_eq!(d.distance_m, None, "the trainer reports no total distance");
    }

    /// Speed + cadence + power + resistance while pedalling. Note the clear
    /// bit 0 ("more data"): the speed field comes first.
    #[test]
    fn indoor_bike_data_with_power_and_cadence() {
        let frame = [
            0x64, 0x00, // flags: speed (bit 0 clear) | cadence | resistance | power
            0xB4, 0x00, // speed 180 -> 1.80 km/h
            0x5A, 0x00, // cadence, wire unit 0.5 -> 90/2 = 45.0 rpm
            0x14, 0x00, // resistance 20 -> 2.0
            0xC8, 0x00, // power 200 W
        ];
        let d = parse_indoor_bike_data(&frame).unwrap();
        assert_eq!(d.speed_kmh, Some(1.80));
        assert_eq!(d.cadence_rpm, Some(45.0));
        assert_eq!(d.resistance, Some(2.0));
        assert_eq!(d.power_w, Some(200));
        assert_eq!(d.heart_rate_bpm, None);
    }

    /// Distance (u24) and heart rate with bit 0 set — that is "no speed field".
    #[test]
    fn indoor_bike_data_with_distance_and_heart_rate() {
        let frame = [
            0x11, 0x02, // flags: more-data | distance | heart-rate
            0x39, 0x30, 0x00, // distance 12345 m
            0x8C, // heart rate 140 bpm
        ];
        let d = parse_indoor_bike_data(&frame).unwrap();
        assert_eq!(d.distance_m, Some(12_345));
        assert_eq!(d.heart_rate_bpm, Some(140));
        assert_eq!(d.power_w, None);
        assert_eq!(d.speed_kmh, None);
    }

    /// A frame that promises a field it does not carry must fail, not guess.
    #[test]
    fn indoor_bike_data_truncated_is_an_error() {
        let frame = [0x41, 0x00, 0xC8]; // power flag set, only one byte left
        assert!(parse_indoor_bike_data(&frame).is_err());
    }

    /// The flags word with "no speed" and nothing else is valid and empty.
    #[test]
    fn indoor_bike_data_empty_flags() {
        let d = parse_indoor_bike_data(&[0x01, 0x00]).unwrap();
        assert_eq!(d, IndoorBikeData::default());
    }

    /// A frame with a clear bit 0 must carry the speed field.
    #[test]
    fn indoor_bike_data_promising_speed_needs_it() {
        assert!(parse_indoor_bike_data(&[0x00, 0x00]).is_err());
    }

    /// The features the real CORE 2 reports: 0x00004003 / 0x0000600C.
    #[test]
    fn fitness_machine_feature_of_the_core_2() {
        let f = FitnessMachineFeature::parse(&[0x03, 0x40, 0x00, 0x00, 0x0C, 0x60, 0x00, 0x00])
            .unwrap();
        assert_eq!(
            f.machine_features(),
            vec!["average-speed", "cadence", "power-measurement"]
        );
        assert_eq!(
            f.target_setting_features(),
            vec![
                "resistance-target",
                "power-target",
                "indoor-bike-simulation-parameters",
                "wheel-circumference"
            ]
        );
    }

    #[test]
    fn fitness_machine_feature_truncated_is_an_error() {
        assert!(FitnessMachineFeature::parse(&[0x03, 0x40, 0x00]).is_err());
    }

    /// Resistance 0..100 step 1, power 0..2000 step 1 — the values read from the
    /// trainer, wire units as sent.
    #[test]
    fn supported_ranges_of_the_core_2() {
        let res = SupportedRange::parse(&[0x00, 0x00, 0x64, 0x00, 0x01, 0x00]).unwrap();
        assert_eq!((res.min, res.max, res.increment), (0, 100, 1));
        let power = SupportedRange::parse(&[0x00, 0x00, 0xD0, 0x07, 0x01, 0x00]).unwrap();
        assert_eq!((power.min, power.max, power.increment), (0, 2000, 1));
        assert!(SupportedRange::parse(&[0x00, 0x00]).is_err());
    }

    #[test]
    fn crank_cadence_from_two_events() {
        // 1 revolution in 1024 ticks == exactly 1 s -> 60 rpm.
        let cadence = crank_cadence_rpm(
            CrankEvent {
                revolutions: 100,
                event_time_1024: 10_000,
            },
            CrankEvent {
                revolutions: 101,
                event_time_1024: 11_024,
            },
        )
        .unwrap();
        assert!((cadence - 60.0).abs() < 0.01);
    }

    #[test]
    fn crank_cadence_wraps_and_reports_no_movement() {
        // Counter wrap from u16::MAX to 0 counts as one revolution.
        let cadence = crank_cadence_rpm(
            CrankEvent {
                revolutions: u16::MAX,
                event_time_1024: 0,
            },
            CrankEvent {
                revolutions: 0,
                event_time_1024: 512,
            },
        )
        .unwrap();
        assert!((cadence - 120.0).abs() < 0.01);
        // No new revolution -> no cadence rather than a division by zero.
        let idle = CrankEvent {
            revolutions: 7,
            event_time_1024: 100,
        };
        assert!(crank_cadence_rpm(idle, idle).is_none());
    }
}
