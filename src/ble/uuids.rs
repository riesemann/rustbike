//! GATT UUIDs of the Wahoo KICKR CORE 2 (firmware 3.0.23), as found by the
//! reconnaissance pass on the real device (see `docs/recon.md`).
//!
//! Only the subset the app actually uses is listed; every constant carries the
//! property set observed on the device, because the direction of a link (who
//! writes, who notifies) is exactly what the protocol work depends on.

use uuid::Uuid;

/// Helper: expand a 16-bit Bluetooth SIG UUID into its 128-bit form.
const fn sig(short: u128) -> Uuid {
    Uuid::from_u128(0x0000_0000_0000_1000_8000_0080_5f9b_34fb | (short << 96))
}

// ---------------------------------------------------------------- standard --

/// Device Information `0x180A`.
pub const DIS_SERVICE: Uuid = sig(0x180A);
pub const DIS_MANUFACTURER: Uuid = sig(0x2A29); // read -> "Wahoo Fitness"
pub const DIS_SERIAL_NUMBER: Uuid = sig(0x2A25); // read -> "123456789"
pub const DIS_HARDWARE_REVISION: Uuid = sig(0x2A27); // read -> "3"
pub const DIS_FIRMWARE_REVISION: Uuid = sig(0x2A26); // read -> "3.0.23"

/// User Data `0x181C` – the rider weight the Wahoo app stored.
pub const USER_DATA_SERVICE: Uuid = sig(0x181C);
pub const USER_DATA_WEIGHT: Uuid = sig(0x2A98); // read, write, 0.005 kg steps

// ------------------------------------------------------- Heart Rate Service --

/// Heart Rate Service `0x180D` — the chest strap, a *second* connection: the
/// trainer does not forward heart rate.
pub const HRS_SERVICE: Uuid = sig(0x180D);
/// Heart Rate Measurement — notify, flags-driven.
pub const HRS_MEASUREMENT: Uuid = sig(0x2A37);
/// Body Sensor Location — read, one byte.
pub const HRS_BODY_SENSOR_LOCATION: Uuid = sig(0x2A38);
/// Battery Service `0x180F` / Battery Level `0x2A19` (present on the strap and
/// on the Zwift Click).
pub const BATTERY_SERVICE: Uuid = sig(0x180F);
pub const BATTERY_LEVEL: Uuid = sig(0x2A19);

/// Generic Attribute Service `0x1801` / Service Changed `0x2A05`.
///
/// This pair belongs to the GATT server itself, not to the device's data: it
/// says "my table of services changed, rediscover me". The app discovers once,
/// on connect, and never needs the notice — and on Windows the stack owns the
/// subscription, so asking for it is refused with `Access Denied`
/// (`HRESULT(0x80070005)`). Skipping it is not a workaround for a device fault;
/// it is leaving the operating system's own bookkeeping alone.
pub const GATT_SERVICE: Uuid = sig(0x1801);
pub const SERVICE_CHANGED: Uuid = sig(0x2A05);

// ------------------------------------------------------------------- FTMS --

/// Fitness Machine Service `0x1826` – the standard control surface.
pub const FTMS_SERVICE: Uuid = sig(0x1826);
/// Fitness Machine Feature – read only, 8 bytes (machine + target-setting bits).
pub const FTMS_FEATURE: Uuid = sig(0x2ACC);
/// Training Status – notify.
pub const FTMS_TRAINING_STATUS: Uuid = sig(0x2AD3);
/// Fitness Machine Control Point – write **and** indicate: requests are written
/// here, the trainer's answer arrives as an indication.
pub const FTMS_CONTROL_POINT: Uuid = sig(0x2AD9);
/// Fitness Machine Status – notify (the trainer's own state changes).
pub const FTMS_STATUS: Uuid = sig(0x2ADA);
/// Indoor Bike Data – notify, the telemetry stream (power is *not* guaranteed
/// to be in every frame; the flags say which fields are present).
pub const FTMS_INDOOR_BIKE_DATA: Uuid = sig(0x2AD2);
/// Supported Resistance Level Range – read, 6 bytes (min, max, step).
pub const FTMS_SUPPORTED_RESISTANCE_RANGE: Uuid = sig(0x2AD6);
/// Supported Power Range – read, 6 bytes (min, max, step).
pub const FTMS_SUPPORTED_POWER_RANGE: Uuid = sig(0x2AD8);

// --------------------------------------------------- Cycling Power Service --

/// Cycling Power Service `0x1818` – the wattmeter proper.
pub const CPS_SERVICE: Uuid = sig(0x1818);
/// Cycling Power Measurement – notify, flags-driven.
pub const CPS_MEASUREMENT: Uuid = sig(0x2A63);
/// Cycling Power Feature – read, 4 bytes.
pub const CPS_FEATURE: Uuid = sig(0x2A65);
/// Sensor Location – read, 1 byte (0x00 = "Other" on a trainer).
pub const CPS_SENSOR_LOCATION: Uuid = sig(0x2A5D);
/// Cycling Power Control Point – write + indicate (offset compensation, crank
/// length, …).
pub const CPS_CONTROL_POINT: Uuid = sig(0x2A66);

// ------------------------------------------------------ Wahoo vendor tree --

/// Wahoo proprietary service `a026ee01…` – carries the trainer's own control
/// characteristics next to the standard FTMS surface.
pub const WAHOO_TRAINER_SERVICE: Uuid = Uuid::from_u128(0xa026ee01_0a7d_4ab3_97fa_f1500f9feb8b);
/// `a026e002` – write-without-response + notify. Reported by the community as
/// the KICKR feature/control characteristic (ERG/grade/gear extensions).
pub const WAHOO_TRAINER_CP: Uuid = Uuid::from_u128(0xa026e002_0a7d_4ab3_97fa_f1500f9feb8b);
/// `a026e004` – notify only (unsolicited trainer data).
pub const WAHOO_TRAINER_DATA: Uuid = Uuid::from_u128(0xa026e004_0a7d_4ab3_97fa_f1500f9feb8b);
/// `a026e03b` – write-without-response + notify.
pub const WAHOO_TRAINER_CP2: Uuid = Uuid::from_u128(0xa026e03b_0a7d_4ab3_97fa_f1500f9feb8b);
/// `a026e005` – write + **indicate**, but it sits *inside* the Cycling Power
/// Service. The community implementations treat this as the trainer's
/// resistance/target control point; it is the only string we have on it.
pub const WAHOO_CP_EXT: Uuid = Uuid::from_u128(0xa026e005_0a7d_4ab3_97fa_f1500f9feb8b);
/// `a026ee0b…` / `a026e037` – write-without-response + notify.
pub const WAHOO_SERVICE_0B: Uuid = Uuid::from_u128(0xa026ee0b_0a7d_4ab3_97fa_f1500f9feb8b);
pub const WAHOO_CHAR_037: Uuid = Uuid::from_u128(0xa026e037_0a7d_4ab3_97fa_f1500f9feb8b);
/// `a026ee06…` / `a026e023` + `a026e018` – both write-without-response + notify.
pub const WAHOO_SERVICE_06: Uuid = Uuid::from_u128(0xa026ee06_0a7d_4ab3_97fa_f1500f9feb8b);
pub const WAHOO_CHAR_023: Uuid = Uuid::from_u128(0xa026e023_0a7d_4ab3_97fa_f1500f9feb8b);
pub const WAHOO_CHAR_018: Uuid = Uuid::from_u128(0xa026e018_0a7d_4ab3_97fa_f1500f9feb8b);

// ------------------------------------------------- virtual shifting (Zwift) --

/// Service `00000001-19ca-4651-86e5-fa29dcdd09d1` – the only service on the
/// trainer that is *not* shared with older KICKR generations, and the one that
/// appears exactly on the models with factory virtual shifting. Working
/// hypothesis (unverified): this is the Zwift virtual-shifting service, where a
/// write of the target gear goes in and the trainer applies the ratio itself.
pub const VS_SERVICE: Uuid = Uuid::from_u128(0x00000001_19ca_4651_86e5_fa29dcdd09d1);
/// `00000002…` – notify.
pub const VS_NOTIFY: Uuid = Uuid::from_u128(0x00000002_19ca_4651_86e5_fa29dcdd09d1);
/// `00000003…` – write-without-response: the candidate command endpoint.
pub const VS_WRITE: Uuid = Uuid::from_u128(0x00000003_19ca_4651_86e5_fa29dcdd09d1);
/// `00000004…` – indicate.
pub const VS_INDICATE: Uuid = Uuid::from_u128(0x00000004_19ca_4651_86e5_fa29dcdd09d1);

/// The **Zwift Click** (the +/− shifter pair) speaks the same service, with three
/// extra characteristics in the same UUID space. Observed on both units
/// (firmware 1.1.0, "Zwift Inc"); the button frames are not decoded yet.
pub const VS_CLICK_A: Uuid = Uuid::from_u128(0x00000100_19ca_4651_86e5_fa29dcdd09d1);
pub const VS_CLICK_B: Uuid = Uuid::from_u128(0x00000101_19ca_4651_86e5_fa29dcdd09d1);
pub const VS_CLICK_C: Uuid = Uuid::from_u128(0x00000102_19ca_4651_86e5_fa29dcdd09d1);
/// The service the Click controllers *advertise* (`0xFC82`); it has no GATT
/// service behind it, it is how Zwift finds its controllers.
pub const ZWIFT_ADVERTISED_SERVICE: Uuid = sig(0xFC82);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sig_short_uuids_expand_correctly() {
        assert_eq!(
            FTMS_SERVICE.to_string(),
            "00001826-0000-1000-8000-00805f9b34fb"
        );
        assert_eq!(
            CPS_MEASUREMENT.to_string(),
            "00002a63-0000-1000-8000-00805f9b34fb"
        );
    }

    #[test]
    fn vendor_uuids_are_128_bit() {
        assert_eq!(
            WAHOO_TRAINER_SERVICE.to_string(),
            "a026ee01-0a7d-4ab3-97fa-f1500f9feb8b"
        );
        assert_eq!(VS_WRITE.to_string(), "00000003-19ca-4651-86e5-fa29dcdd09d1");
    }
}
