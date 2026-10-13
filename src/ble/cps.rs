//! Decoder for the Cycling Power Measurement characteristic (`0x2A63`) — the
//! wattmeter proper.
//!
//! Same discipline as [`crate::ble::ftms`]: a flags word decides the layout, and
//! [`parse_cycling_power`] returns exactly the fields the frame carried.

use crate::ble::ftms::{CrankEvent, ParseError};

// Cycling Power Measurement flags.
const PEDAL_BALANCE: u16 = 0x0001;
const ACCUMULATED_TORQUE: u16 = 0x0004;
const WHEEL_REVOLUTION_DATA: u16 = 0x0010;
const CRANK_REVOLUTION_DATA: u16 = 0x0020;
const EXTREME_FORCES: u16 = 0x0040;
const EXTREME_TORQUES: u16 = 0x0080;
const EXTREME_ANGLES: u16 = 0x0100;
const TOP_DEAD_SPOT: u16 = 0x0200;
const BOTTOM_DEAD_SPOT: u16 = 0x0400;
const ACCUMULATED_ENERGY: u16 = 0x0800;
const OFFSET_COMPENSATION: u16 = 0x1000;

/// One Cycling Power Measurement frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CyclingPower {
    /// Instantaneous power in watts (always present in this characteristic).
    pub power_w: i16,
    /// Pedal power balance in percent (wire unit 0.5 %).
    pub pedal_balance_pct: Option<f64>,
    /// Accumulated torque in Nm (wire unit 1/32 Nm).
    pub accumulated_torque_nm: Option<f64>,
    pub wheel: Option<WheelEvent>,
    pub crank: Option<CrankEvent>,
    /// Extreme force magnitudes in N (max, min).
    pub extreme_forces_n: Option<(i16, i16)>,
    /// Accumulated energy in kJ (wire unit kJ).
    pub accumulated_energy_kj: Option<u16>,
    /// True when the frame carries the offset-compensation indicator bit.
    pub offset_compensation_pending: Option<bool>,
}

/// Wheel revolution data: cumulative revolutions plus the last event time in
/// 1/2048 s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WheelEvent {
    pub revolutions: u32,
    pub event_time_2048: u16,
}

/// Parse a Cycling Power Measurement frame.
pub fn parse_cycling_power(bytes: &[u8]) -> Result<CyclingPower, ParseError> {
    let mut r = Reader::new(bytes);
    let flags = r.u16()?;
    let mut p = CyclingPower {
        power_w: r.i16()?,
        ..Default::default()
    };

    if flags & PEDAL_BALANCE != 0 {
        p.pedal_balance_pct = Some(r.u8()? as f64 / 2.0);
    }
    if flags & ACCUMULATED_TORQUE != 0 {
        p.accumulated_torque_nm = Some(r.u16()? as f64 / 32.0);
    }
    if flags & WHEEL_REVOLUTION_DATA != 0 {
        let revolutions = r.u32()?;
        let event_time_2048 = r.u16()?;
        p.wheel = Some(WheelEvent {
            revolutions,
            event_time_2048,
        });
    }
    if flags & CRANK_REVOLUTION_DATA != 0 {
        let revolutions = r.u16()?;
        let event_time_1024 = r.u16()?;
        p.crank = Some(CrankEvent {
            revolutions,
            event_time_1024,
        });
    }
    if flags & EXTREME_FORCES != 0 {
        p.extreme_forces_n = Some((r.i16()?, r.i16()?));
    }
    if flags & EXTREME_TORQUES != 0 {
        let _max = r.i16()?;
        let _min = r.i16()?;
    }
    if flags & EXTREME_ANGLES != 0 {
        let _packed = r.u24()?; // 12-bit max + 12-bit min, not needed yet
    }
    if flags & TOP_DEAD_SPOT != 0 {
        let _ = r.u16()?;
    }
    if flags & BOTTOM_DEAD_SPOT != 0 {
        let _ = r.u16()?;
    }
    if flags & ACCUMULATED_ENERGY != 0 {
        p.accumulated_energy_kj = Some(r.u16()?);
    }
    if flags & OFFSET_COMPENSATION != 0 {
        p.offset_compensation_pending = Some(true);
    }
    Ok(p)
}

/// The Cycling Power Feature word (`0x2A65`), with the bit names that matter
/// for a trainer.
pub fn describe_cycling_power_feature(word: u32) -> Vec<&'static str> {
    const NAMES: [(u32, &str); 16] = [
        (0x0001, "pedal-power-balance"),
        (0x0002, "accumulated-torque"),
        (0x0004, "wheel-revolution-data"),
        (0x0008, "crank-revolution-data"),
        (0x0010, "extreme-magnitudes"),
        (0x0020, "extreme-angles"),
        (0x0040, "dead-spot-angles"),
        (0x0080, "accumulated-energy"),
        (0x0100, "offset-compensation-indicator"),
        (0x0200, "offset-compensation"),
        (0x0400, "measurement-content-masking"),
        (0x0800, "multiple-sensor-locations"),
        (0x1000, "crank-length-adjustment"),
        (0x2000, "chain-length-adjustment"),
        (0x4000, "chain-weight-adjustment"),
        (0x8000, "span-length-adjustment"),
    ];
    NAMES
        .iter()
        .filter(|(bit, _)| word & bit != 0)
        .map(|(_, name)| *name)
        .collect()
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

    fn u32(&mut self) -> Result<u32, ParseError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bare frame: flags 0x0000, instantaneous power only.
    #[test]
    fn cycling_power_minimal_frame() {
        let p = parse_cycling_power(&[0x00, 0x00, 0x2C, 0x01]).unwrap();
        assert_eq!(p.power_w, 300);
        assert_eq!(p.pedal_balance_pct, None);
        assert_eq!(p.crank, None);
    }

    /// Negative instantaneous power is legal (coasting on a direct-drive unit).
    #[test]
    fn cycling_power_signed_power() {
        let p = parse_cycling_power(&[0x00, 0x00, 0xEC, 0xFF]).unwrap();
        assert_eq!(p.power_w, -20);
    }

    /// Flags 0x0021: pedal balance + crank revolution data, the layout the
    /// trainer uses when the rider is pedalling.
    #[test]
    fn cycling_power_with_balance_and_crank_data() {
        let frame = [
            0x21, 0x00, // flags: pedal balance | crank revolution data
            0xC8, 0x00, // power 200 W
            0x64, // pedal balance 100 -> 50.0 %
            0x10, 0x27, // crank revolutions 10000
            0x00, 0x10, // last crank event 4096/1024 s
        ];
        let p = parse_cycling_power(&frame).unwrap();
        assert_eq!(p.power_w, 200);
        assert_eq!(p.pedal_balance_pct, Some(50.0));
        assert_eq!(
            p.crank,
            Some(CrankEvent {
                revolutions: 10_000,
                event_time_1024: 4096
            })
        );
        assert_eq!(p.wheel, None);
    }

    /// Flags 0x0814: accumulated torque, wheel revolution data, energy.
    #[test]
    fn cycling_power_with_wheel_torque_and_energy() {
        let frame = [
            0x14, 0x08, // flags: accumulated torque | wheel revolution data | energy
            0x2C, 0x01, // power 300 W
            0x20, 0x00, // accumulated torque 32 -> 1.0 Nm
            0x39, 0x30, 0x00, 0x00, // wheel revolutions 12345
            0x00, 0x08, // last wheel event 2048/2048 s
            0x64, 0x00, // accumulated energy 100 kJ
        ];
        let p = parse_cycling_power(&frame).unwrap();
        assert_eq!(p.accumulated_torque_nm, Some(1.0));
        assert_eq!(
            p.wheel,
            Some(WheelEvent {
                revolutions: 12_345,
                event_time_2048: 2048
            })
        );
        assert_eq!(p.accumulated_energy_kj, Some(100));
    }

    /// Extreme forces need the flags bit or they are not read.
    #[test]
    fn cycling_power_with_extreme_forces() {
        let frame = [
            0x40, 0x00, // flags: extreme force magnitudes
            0x2C, 0x01, // power 300 W
            0xE8, 0x03, // max force 1000 N
            0xF4, 0x01, // min force 500 N
        ];
        let p = parse_cycling_power(&frame).unwrap();
        assert_eq!(p.extreme_forces_n, Some((1000, 500)));
    }

    #[test]
    fn cycling_power_truncated_is_an_error() {
        assert!(parse_cycling_power(&[0x00, 0x00, 0x2C]).is_err());
        assert!(parse_cycling_power(&[0x21, 0x00, 0xC8, 0x00]).is_err()); // balance missing
    }

    /// The feature word the CORE 2 reports: 0x0000120E.
    #[test]
    fn cycling_power_feature_of_the_core_2() {
        assert_eq!(
            describe_cycling_power_feature(0x120E),
            vec![
                "accumulated-torque",
                "wheel-revolution-data",
                "crank-revolution-data",
                "offset-compensation",
                "crank-length-adjustment"
            ]
        );
    }
}
