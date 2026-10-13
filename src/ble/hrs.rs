//! Decoder for the Heart Rate Service (`0x180D`) — the chest strap.
//!
//! Pure functions over `&[u8]`, like the other decoder modules: no Bluetooth, so
//! every flag combination is unit-testable. The field order is flag-driven, and
//! the one trap in this layout is that Expended Energy comes *before* the RR
//! intervals although the specification's prose lists it later.

/// A packet that does not match its own flags byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("heart rate packet too short: {got} bytes")]
    Truncated { got: usize },
}

/// Sensor contact state — two flags, and only their combination means anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contact {
    /// The strap does not report contact at all; its numbers are still valid.
    NotSupported,
    /// Contact is supported but not detected: the strap is not being worn.
    NotDetected,
    Detected,
}

/// One Heart Rate Measurement frame.
#[derive(Debug, Clone, PartialEq)]
pub struct HeartRate {
    pub bpm: u16,
    pub contact: Contact,
    /// Expended energy in kilojoules, when the strap sends it.
    pub energy_kj: Option<u16>,
    /// RR intervals in milliseconds, in the order they arrived. Deliberately
    /// unfiltered — artefact filtering belongs to the layer that aggregates.
    pub rr_ms: Vec<f64>,
}

// Flags of `0x2A37`.
const VALUE_IS_U16: u8 = 0x01;
const CONTACT_DETECTED: u8 = 0x02;
const CONTACT_SUPPORTED: u8 = 0x04;
const ENERGY_PRESENT: u8 = 0x08;
const RR_PRESENT: u8 = 0x10;

/// Parse a Heart Rate Measurement packet.
pub fn parse_heart_rate(bytes: &[u8]) -> Result<HeartRate, ParseError> {
    let Some(&flags) = bytes.first() else {
        return Err(ParseError::Truncated { got: 0 });
    };
    let mut offset = 1;

    let bpm = if flags & VALUE_IS_U16 != 0 {
        let value = read_u16(bytes, offset)?;
        offset += 2;
        value
    } else {
        let Some(&value) = bytes.get(offset) else {
            return Err(ParseError::Truncated { got: bytes.len() });
        };
        offset += 1;
        u16::from(value)
    };

    let contact = match (
        flags & CONTACT_SUPPORTED != 0,
        flags & CONTACT_DETECTED != 0,
    ) {
        (false, _) => Contact::NotSupported,
        (true, false) => Contact::NotDetected,
        (true, true) => Contact::Detected,
    };

    let mut energy_kj = None;
    if flags & ENERGY_PRESENT != 0 {
        energy_kj = Some(read_u16(bytes, offset)?);
        offset += 2;
    }

    let mut rr_ms = Vec::new();
    if flags & RR_PRESENT != 0 {
        // As many complete 2-byte values as the packet holds; a trailing odd
        // byte is ignored rather than treated as an error.
        while offset + 1 < bytes.len() {
            let raw = read_u16(bytes, offset)?;
            offset += 2;
            rr_ms.push(f64::from(raw) * 1000.0 / 1024.0);
        }
    }

    Ok(HeartRate {
        bpm,
        contact,
        energy_kj,
        rr_ms,
    })
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, ParseError> {
    match (bytes.get(offset), bytes.get(offset + 1)) {
        (Some(lo), Some(hi)) => Ok(u16::from_le_bytes([*lo, *hi])),
        _ => Err(ParseError::Truncated { got: bytes.len() }),
    }
}

/// Body Sensor Location (`0x2A38`) as a readable name.
pub fn body_sensor_location(value: u8) -> &'static str {
    match value {
        0 => "other",
        1 => "chest",
        2 => "wrist",
        3 => "finger",
        4 => "hand",
        5 => "ear lobe",
        6 => "foot",
        _ => "reserved",
    }
}

/// Battery level (`0x2A19`) as a percentage, `None` when the value is the
/// "unknown" marker.
pub fn battery_percent(value: u8) -> Option<u8> {
    (value <= 100).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_zero_carries_a_u8_heart_rate() {
        let parsed = parse_heart_rate(&[0x00, 0x5A]).unwrap();
        assert_eq!(parsed.bpm, 90);
        assert_eq!(parsed.contact, Contact::NotSupported);
        assert!(parsed.energy_kj.is_none());
        assert!(parsed.rr_ms.is_empty());
    }

    #[test]
    fn bit_zero_switches_to_a_u16_heart_rate() {
        let parsed = parse_heart_rate(&[0x01, 0x2C, 0x01]).unwrap();
        assert_eq!(parsed.bpm, 300);
    }

    #[test]
    fn contact_needs_both_flags() {
        assert_eq!(
            parse_heart_rate(&[0x02, 0x46]).unwrap().contact,
            Contact::NotSupported,
            "detected without supported means nothing"
        );
        assert_eq!(
            parse_heart_rate(&[0x04, 0x46]).unwrap().contact,
            Contact::NotDetected
        );
        assert_eq!(
            parse_heart_rate(&[0x06, 0x46]).unwrap().contact,
            Contact::Detected
        );
    }

    #[test]
    fn energy_sits_between_heart_rate_and_the_rr_intervals() {
        // flags 0x1F: u16 value | contact | energy | RR — the field order test.
        let packet = [
            0x1F, // flags
            0x2C, 0x01, // 300 bpm (u16)
            0x64, 0x00, // 100 kJ
            0x00, 0x04, // RR raw 1024 -> 1000 ms
            0x00, 0x02, // RR raw 512 -> 500 ms
        ];
        let parsed = parse_heart_rate(&packet).unwrap();
        assert_eq!(parsed.bpm, 300);
        assert_eq!(parsed.contact, Contact::Detected);
        assert_eq!(parsed.energy_kj, Some(100));
        assert_eq!(parsed.rr_ms, vec![1000.0, 500.0]);
    }

    /// A trailing odd byte after a complete RR value is ignored.
    #[test]
    fn a_stray_trailing_byte_is_not_an_error() {
        // flags RR | heart rate 70 | RR raw 1024 = 1000 ms | one stray byte
        let parsed = parse_heart_rate(&[0x10, 0x46, 0x00, 0x04, 0x7F]).unwrap();
        assert_eq!(parsed.bpm, 70);
        assert_eq!(parsed.rr_ms, vec![1000.0]);
    }

    #[test]
    fn truncated_packets_are_errors() {
        assert!(parse_heart_rate(&[]).is_err());
        assert!(parse_heart_rate(&[0x00]).is_err(), "heart rate missing");
        assert!(parse_heart_rate(&[0x01, 0x2C]).is_err(), "u16 value halved");
        assert!(
            parse_heart_rate(&[0x08, 0x46, 0x64]).is_err(),
            "energy halved"
        );
    }

    /// With contact "detected" but a strange value, the parse is still correct:
    /// the number is what the device sent.
    #[test]
    fn odd_values_are_passed_through_faithfully() {
        let parsed = parse_heart_rate(&[0x06, 0x00]).unwrap();
        assert_eq!(parsed.bpm, 0);
        assert_eq!(parsed.contact, Contact::Detected);
    }

    #[test]
    fn auxiliary_values_are_named() {
        assert_eq!(body_sensor_location(1), "chest");
        assert_eq!(body_sensor_location(99), "reserved");
        assert_eq!(battery_percent(87), Some(87));
        assert_eq!(battery_percent(255), None, "0xFF means unknown");
    }
}
