//! The SwitchBot fan: what its advertisement says, and the frames that drive it.
//!
//! One fan of the market answers to an app without a hub, an account or a cloud — SwitchBot's — and its
//! radio is plain BLE: the commands are bytes written to one GATT characteristic, and the fan answers on
//! another. That is what makes a fan usable from this app at all; the fans of the other vendors are
//! Wi-Fi devices whose control path runs through their cloud, and a Bluetooth app has no lane there.
//!
//! The protocol is **ported, not guessed**: the frames and the bit layouts below are the constants of
//! `pySwitchbot` (MIT) — the library Home Assistant itself drives these devices with — and the state
//! layout was then verified against a real Standing Fan, which is what the test vectors are made of.
//!
//! Two records of the advertisement matter, and they answer different questions:
//!
//! - the **service record** (`0xFD3D`, older devices `0x0D00`) says *which* device this is — one model
//!   byte in front of it on older devices (`7E`/`5E` = Circulator Fan, which is what the rider's fan
//!   sends as `7E 40 41`), or a four-byte id at its end on newer ones (`00 11 07 60` = Standing Fan,
//!   `00 11 B3 40` = Circulator Fan Pro);
//! - the **manufacturer record** (company `0x0969`) says what it is doing — six address bytes first, then
//!   the sequence number, a state byte (bit 7 running, bits 6–4 mode, bits 3–2 night light, bit 1
//!   oscillating sideways, bit 0 up and down), a byte whose bit 7 is "charging" and whose low seven bits
//!   are the battery, and the speed in percent.
//!
//! The fan broadcasts that state on its own, so a list can show what it does without connecting to it —
//! and a rider who set the speed on the fan's own remote sees it here, not just what the app last sent.

use crate::ble::DeviceInfo;

/// SwitchBot's manufacturer id (`2409`): the record the state is in.
pub const COMPANY_ID: u16 = 0x0969;

/// The service records a SwitchBot device puts its model into, newest first.
///
/// Compared without case: the device list spells a 16-bit UUID `0xFD3D` (see [`crate::ble::short_uuid`]),
/// and the rider's own fan announces itself as `0xFD3D`. A lookup that insisted on one spelling is how this
/// app came to hold a fan's complete advertisement and still call it a device it cannot drive.
const MODEL_RECORDS: [&str; 2] = ["0xfd3d", "0x0d00"];

/// `57 0F 41` in front of everything that changes the fan, `57 0F 42` in front of a question.
const HEAD: [u8; 3] = [0x57, 0x0F, 0x41];
const HEAD_ASK: [u8; 3] = [0x57, 0x0F, 0x42];

/// Which SwitchBot fan this is.
///
/// The three models differ in their advertisement layout, so which one answers decides how its state is
/// read: the Circulator Fan leaves the charging flag out (its battery byte's top bit is not that), the
/// Standing Fan has it, and the Circulator Fan Pro swaps the battery and the state byte around.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Model {
    /// The fan that announced itself on the rider's desk (`WoFan2`, service record `7E 40 41`).
    CirculatorFan,
    StandingFan,
    /// The Circulator Fan Pro (`W1160`) — it shares its advertisement layout with a ceiling fan, and that
    /// layout is *not* the Standing Fan's.
    CirculatorFanPro,
}

impl Model {
    /// The name a list row shows.
    pub fn name(self) -> &'static str {
        match self {
            Model::CirculatorFan => "Circulator Fan",
            Model::StandingFan => "Standing Fan",
            Model::CirculatorFanPro => "Circulator Fan Pro",
        }
    }

    /// The model a service record names, if it names one this app drives.
    ///
    /// Two generations of advertisement, and the reference implementation reads them in this order: the
    /// older one puts a single model byte in front of the record (`0x7E` as `~` and `0x5E` as `^` are the
    /// Circulator Fan — measured: the rider's fan sends the three bytes `7E 40 41`), the newer one leads
    /// with its address and ends with a four-byte model id (`00 11 07 60` = Standing Fan,
    /// `00 11 B3 40` = Circulator Fan Pro).
    fn from_service_record(payload: &[u8]) -> Option<Self> {
        if let Some(first) = payload.first() {
            match first & 0b0111_1111 {
                0x7E | 0x5E => return Some(Model::CirculatorFan),
                _ => {}
            }
        }
        if payload.len() <= 5 {
            return None;
        }
        let len = payload.len();
        for suffix in [&payload[len - 4..], &payload[len - 5..len - 1]] {
            match suffix {
                [0x00 | 0x01, 0x11, 0x07, 0x60] => return Some(Model::StandingFan),
                [0x00 | 0x01, 0x11, 0xB3, 0x40] => return Some(Model::CirculatorFanPro),
                _ => {}
            }
        }
        None
    }
}

/// What the fan says about itself right now, read out of its advertisement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct State {
    pub sequence: u8,
    pub running: bool,
    /// 1 normal, 2 natural, 3 sleep, 4 baby, 5 custom natural; anything else is a mode this app does not
    /// know and is kept as the number it is.
    pub mode: u8,
    pub night_light: u8,
    pub sideways: bool,
    pub up_and_down: bool,
    pub battery: u8,
    pub charging: bool,
    /// The speed in percent (1–100).
    pub speed: u8,
}

impl State {
    /// The mode's name, when this app knows it.
    pub fn mode_name(&self) -> Option<&'static str> {
        match self.mode {
            1 => Some("normal"),
            2 => Some("natural"),
            3 => Some("sleep"),
            4 => Some("baby"),
            5 => Some("custom natural"),
            _ => None,
        }
    }
}

/// A SwitchBot fan and its state, as its advertisement tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub model: Model,
    pub state: State,
}

/// The fan this device is, and what it says it is doing — `None` for anything that is not a SwitchBot fan.
pub fn read(device: &DeviceInfo) -> Option<Reading> {
    let model = MODEL_RECORDS
        .iter()
        .find_map(|record| {
            device
                .service_data
                .iter()
                .find(|(uuid, _)| uuid.eq_ignore_ascii_case(record))
        })
        .and_then(|(_, payload)| Model::from_service_record(payload))?;
    let payload = device
        .manufacturer_data
        .iter()
        .find(|(company, _)| *company == COMPANY_ID)
        .map(|(_, payload)| payload)?;
    // Ten bytes at least: the six address bytes, the sequence number and the three state bytes.
    if payload.len() < 10 {
        return None;
    }
    let data = &payload[6..];
    let state = match model {
        // The Circulator Fan and the Standing Fan share these offsets; only the charging flag is the
        // Standing Fan's, so the other one reports "not charging" rather than a bit of its battery.
        Model::CirculatorFan | Model::StandingFan => State {
            sequence: data[0],
            running: data[1] & 0b1000_0000 != 0,
            mode: (data[1] & 0b0111_0000) >> 4,
            night_light: (data[1] & 0b0000_1100) >> 2,
            sideways: data[1] & 0b0000_0010 != 0,
            up_and_down: data[1] & 0b0000_0001 != 0,
            battery: data[2] & 0b0111_1111,
            charging: model == Model::StandingFan && data[2] & 0b1000_0000 != 0,
            speed: data[3] & 0b0111_1111,
        },
        Model::CirculatorFanPro => State {
            sequence: data[0],
            running: data[2] & 0b1000_0000 != 0,
            mode: (data[2] & 0b0111_0000) >> 4,
            night_light: if data[2] & 0b0000_0100 != 0 {
                if data[2] & 0b0000_1000 != 0 { 2 } else { 1 }
            } else {
                0
            },
            sideways: data[2] & 0b0000_0010 != 0,
            up_and_down: data[2] & 0b0000_0001 != 0,
            battery: data[1] & 0b0111_1111,
            charging: data[1] & 0b1000_0000 != 0,
            speed: data[3] & 0b0111_1111,
        },
    };
    Some(Reading { model, state })
}

/// The frame that starts the fan.
///
/// A fan that is *off* takes a bare speed as a note and stays where it is — the reference implementation
/// switches it on by `turn_on` and sets the speed after, and so does this app.
pub fn turn_on() -> Vec<u8> {
    [HEAD.as_slice(), &[0x01, 0x01]].concat()
}

/// The frame that stops it.
pub fn turn_off() -> Vec<u8> {
    [HEAD.as_slice(), &[0x01, 0x02]].concat()
}

/// The frame that sets the speed in percent. Out-of-range values are clamped rather than sent: a fan does
/// not need a 0 % it would read as "off" and an `u8` overflow would be a speed nobody asked for.
pub fn speed(percent: u8) -> Vec<u8> {
    let percent = percent.clamp(1, 100);
    [HEAD.as_slice(), &[0x03, 0x02, percent]].concat()
}

/// The frame that sets the mode (1 normal, 2 natural, 3 sleep, 4 baby, 5 custom natural).
pub fn mode(mode: u8) -> Vec<u8> {
    [HEAD.as_slice(), &[0x03, 0x01, mode]].concat()
}

/// The frame that asks for the fan's own state (its answer is the notification).
pub fn ask_state() -> Vec<u8> {
    [HEAD_ASK.as_slice(), &[0x81, 0x02]].concat()
}

/// The state the fan reports when it is *asked* — its answer to [`ask_state`].
///
/// A different layout from the advertisement, and the one that cannot go stale: the advertisement is a
/// broadcast a driver may read minutes old out of BlueZ's cache, while this comes out of the answer to a
/// question asked just now. Offsets are the reference implementation's `_parse_basic_info`: the battery
/// (low seven bits), a state byte (bit 7 running, bits 6/5 oscillating sideways/up and down), the mode in
/// the low three bits of byte 8, the speed in byte 9. What the answer does not carry — the charging flag
/// and the night light — stays at its default rather than being invented.
pub fn parse_answer(answer: &[u8]) -> Option<State> {
    if answer.len() < 10 {
        return None;
    }
    Some(State {
        sequence: 0,
        running: answer[3] & 0b1000_0000 != 0,
        mode: answer[8] & 0b0000_0111,
        night_light: 0,
        sideways: answer[3] & 0b0100_0000 != 0,
        up_and_down: answer[3] & 0b0010_0000 != 0,
        battery: answer[2] & 0b0111_1111,
        charging: false,
        speed: answer[9],
    })
}

/// Why the fan refused a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The device wants a password (a key from the SwitchBot account) — a fan does not, so this is
    /// worth saying out loud when it happens: it means the device is not the plain one this module reads.
    PasswordRequired,
    WrongPassword,
    /// Something else, the first byte of the answer.
    Unexpected(u8),
}

/// What the fan answered to a command: its notifications are one byte for "done", and the two known
/// refusals.
pub fn verdict(notification: &[u8]) -> Result<(), Refusal> {
    match notification {
        [0x01, ..] => Ok(()),
        [0x07, ..] => Err(Refusal::PasswordRequired),
        [0x09, ..] => Err(Refusal::WrongPassword),
        [other, ..] => Err(Refusal::Unexpected(*other)),
        [] => Err(Refusal::Unexpected(0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rider's fan as it announced itself (`WoFan2`): the service record is the measured `7E 40 41`,
    /// the state bytes are the measured ones, and the address is made up — the app has no business
    /// carrying one around, and a test has even less.
    fn announced_fan(state_bytes: [u8; 4]) -> DeviceInfo {
        DeviceInfo {
            name: "WoFan2".into(),
            address: "AA:BB:CC:DD:EE:FF".into(),
            manufacturer_data: vec![(
                COMPANY_ID,
                [&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF][..], &state_bytes].concat(),
            )],
            // `0xFD3D`, because that is the spelling the advertisement reaches this app in (measured) —
            // a fixture in the other case is a fixture that hides this class of bug.
            service_data: vec![("0xFD3D".into(), vec![0x7E, 0x40, 0x41])],
            ..Default::default()
        }
    }

    /// The same fan as a *Standing* Fan: newer devices lead their service record with the address and
    /// name their model in its last four bytes.
    fn newer_fan(state_bytes: [u8; 4], model: [u8; 4]) -> DeviceInfo {
        let mut fan = announced_fan(state_bytes);
        fan.service_data = vec![(
            "0xFD3D".into(),
            [&[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF][..], &model].concat(),
        )];
        fan
    }

    /// What a fan that runs at 40 % in "normal" said: measured on the rider's fan, one byte at a time.
    #[test]
    fn the_manufacturer_record_says_whether_the_fan_runs_and_how_fast() {
        let fan = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        let reading = read(&fan).expect("a fan");
        assert_eq!(
            reading.model,
            Model::CirculatorFan,
            "one model byte in front of the record, as the measured one has"
        );
        let state = reading.state;
        assert!(state.running, "bit 7 of the state byte is the fan running");
        assert_eq!(state.mode_name(), Some("normal"));
        assert_eq!(state.speed, 40);
        assert_eq!(state.battery, 65);
        assert!(!state.sideways && !state.up_and_down, "not oscillating");
        assert!(
            !state.charging,
            "this model has no charging flag - the top bit is part of nothing here"
        );
    }

    /// A fan that stopped, is charging and oscillates: every bit of the layout is used by something, so
    /// the reading is pinned against a second state than the measured one.
    #[test]
    fn a_stopped_and_charging_fan_reads_as_stopped_and_charging() {
        // A Standing Fan: state byte mode 3 (sleep), night light 1, sideways on; battery byte charging, 12 %
        let fan = newer_fan([0x09, 0x36, 0x8C, 0x0A], [0x00, 0x11, 0x07, 0x60]);
        assert_eq!(read(&fan).expect("a fan").model, Model::StandingFan);
        let state = read(&fan).expect("a fan").state;
        assert!(!state.running);
        assert_eq!(state.mode_name(), Some("sleep"));
        assert_eq!(state.night_light, 1);
        assert!(state.sideways && !state.up_and_down);
        assert!(state.charging, "this model's battery byte carries the flag");
        assert_eq!(state.battery, 12);
        assert_eq!(state.speed, 10);
    }

    /// Two generations announce their model differently, and the *measured* fan is the older one: a
    /// three-byte record would look like "nothing this app drives" if only the four-byte suffix were read.
    #[test]
    fn a_three_byte_service_record_still_names_the_model() {
        let fan = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        assert_eq!(read(&fan).expect("a fan").model, Model::CirculatorFan);

        let mut other_byte = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        other_byte.service_data = vec![("0xFD3D".into(), vec![0x5E, 0x40, 0x41])];
        assert_eq!(
            read(&other_byte).expect("a fan").model,
            Model::CirculatorFan
        );

        let mut foreign = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        foreign.service_data = vec![("0xFD3D".into(), vec![0x64, 0x40, 0x41])];
        assert!(read(&foreign).is_none(), "a contact sensor is not a fan");
    }

    /// The model lives in the service record — and a record with one trailing byte still names it.
    #[test]
    fn the_service_record_names_the_model() {
        for model in [[0x00, 0x11, 0x07, 0x60], [0x01, 0x11, 0x07, 0x60]] {
            let fan = newer_fan([0x07, 0x9C, 0x41, 0x28], model);
            assert_eq!(
                read(&fan).map(|reading| reading.model),
                Some(Model::StandingFan)
            );
        }

        // A record with one trailing byte names its model one byte further left.
        let mut trailing = newer_fan([0x07, 0x9C, 0x41, 0x28], [0x00, 0x11, 0x07, 0x60]);
        trailing.service_data = vec![(
            "0xFD3D".into(),
            [
                &[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF][..],
                &[0x00, 0x11, 0x07, 0x60, 0x00],
            ]
            .concat(),
        )];
        assert_eq!(
            read(&trailing).map(|reading| reading.model),
            Some(Model::StandingFan)
        );

        let pro = newer_fan([0x07, 0x00, 0x40, 0x28], [0x00, 0x11, 0xB3, 0x40]);
        assert_eq!(
            read(&pro).map(|reading| reading.model),
            Some(Model::CirculatorFanPro)
        );
    }

    /// The Circulator Fan Pro carries battery and state the other way round (its layout comes from the
    /// reference implementation, not from a device of the rider's) — the point of the test is that the
    /// two layouts are not mixed up.
    #[test]
    fn the_circulator_fan_pro_is_read_by_its_own_layout() {
        let pro = newer_fan([0x07, 0x41, 0x94, 0x28], [0x00, 0x11, 0xB3, 0x40]);
        let state = read(&pro).expect("a fan").state;
        assert_eq!(state.battery, 65, "the battery is in byte 1 here");
        assert!(state.running, "the state byte is byte 2 here");
        assert_eq!(state.speed, 40);
        assert!(!state.charging);
    }

    /// The record's spelling is not the lookup's business: the list writes `0xFD3D` and a config or a
    /// fixture may write anything, and the same advertisement has to read as the same fan either way.
    #[test]
    fn the_service_record_is_matched_whatever_its_case_is() {
        for spelling in ["0xFD3D", "0xfd3d", "0xFd3D"] {
            let mut fan = announced_fan([0x07, 0x9C, 0x41, 0x28]);
            fan.service_data = vec![(spelling.to_string(), vec![0x7E, 0x40, 0x41])];
            assert_eq!(
                read(&fan).map(|reading| reading.model),
                Some(Model::CirculatorFan),
                "{spelling} is the same record"
            );
        }
        // …and the model's own bytes are as case-free as the record's name.
        let mut old_generation = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        old_generation.service_data = vec![("0x0D00".to_string(), vec![0x7E, 0x40, 0x41])];
        assert!(
            read(&old_generation).is_some(),
            "the older record works too"
        );
    }

    /// A SwitchBot device that is not a fan of these two kinds is not offered as one — and neither is a
    /// device whose record is too short to be a state.
    #[test]
    fn another_switchbot_and_a_short_record_are_not_a_fan() {
        let meter = newer_fan([0x07, 0x9C, 0x41, 0x28], [0x00, 0x11, 0x07, 0x63]);
        assert!(read(&meter).is_none(), "a kind this app does not drive");

        let mut short = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        short.manufacturer_data = vec![(
            COMPANY_ID,
            vec![0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x07, 0x9C, 0x41],
        )];
        assert!(read(&short).is_none(), "nine bytes are not a state");

        let mut foreign = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        foreign.service_data.clear();
        assert!(read(&foreign).is_none(), "no service record, no model");

        let mut other = announced_fan([0x07, 0x9C, 0x41, 0x28]);
        other.manufacturer_data = vec![(
            0x004C,
            vec![0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x07, 0x9C, 0x41, 0x28],
        )];
        assert!(
            read(&other).is_none(),
            "the state record has to be SwitchBot's"
        );
    }

    /// The frames are the reference implementation's, byte for byte: this is the part of the work that
    /// must not drift, because a wrong frame is a command the fan ignores.
    #[test]
    fn the_frames_are_the_ones_the_reference_implementation_sends() {
        assert_eq!(turn_on(), vec![0x57, 0x0F, 0x41, 0x01, 0x01]);
        assert_eq!(turn_off(), vec![0x57, 0x0F, 0x41, 0x01, 0x02]);
        assert_eq!(speed(40), vec![0x57, 0x0F, 0x41, 0x03, 0x02, 0x28]);
        assert_eq!(mode(1), vec![0x57, 0x0F, 0x41, 0x03, 0x01, 0x01]);
        assert_eq!(ask_state(), vec![0x57, 0x0F, 0x42, 0x81, 0x02]);
    }

    /// A speed outside the range is clamped, not wrapped: the curve is configurable, and a rider who
    /// types 0 or 120 wants the end of the range, not a random speed.
    #[test]
    fn a_speed_outside_the_range_is_clamped() {
        assert_eq!(speed(0), vec![0x57, 0x0F, 0x41, 0x03, 0x02, 0x01]);
        assert_eq!(speed(100), vec![0x57, 0x0F, 0x41, 0x03, 0x02, 0x64]);
        assert_eq!(speed(200), vec![0x57, 0x0F, 0x41, 0x03, 0x02, 0x64]);
    }

    /// A fan that is asked answers with its own state — the reading that cannot be a stale broadcast.
    #[test]
    fn an_asked_fan_answers_with_its_state() {
        // 65 % battery, running, oscillating sideways, mode normal, 55 % — the shape of the reference
        // implementation's basic-info answer.
        let answer = [0x01, 0x00, 0x41, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x01, 0x37];
        let state = parse_answer(&answer).expect("a state");
        assert!(state.running);
        assert_eq!(state.battery, 65);
        assert!(state.sideways && !state.up_and_down);
        assert_eq!(state.mode_name(), Some("normal"));
        assert_eq!(state.speed, 55);

        let stopped = [0x01, 0x00, 0x41, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x0F];
        assert!(!parse_answer(&stopped).expect("a state").running);
        assert!(
            parse_answer(&[0x01, 0x00, 0x41]).is_none(),
            "too short to be one"
        );
    }

    /// The fan's answer decides whether the app believes a command landed — and the two refusals are
    /// worth telling apart from "something else".
    #[test]
    fn a_refusal_says_which_one_it_is() {
        assert_eq!(verdict(&[0x01]), Ok(()));
        assert_eq!(verdict(&[0x01, 0x00]), Ok(()));
        assert_eq!(verdict(&[0x07]), Err(Refusal::PasswordRequired));
        assert_eq!(verdict(&[0x09]), Err(Refusal::WrongPassword));
        assert_eq!(verdict(&[0x05, 0x01]), Err(Refusal::Unexpected(0x05)));
        assert_eq!(verdict(&[]), Err(Refusal::Unexpected(0)));
    }
}
