//! Zwift's own BLE protocol for virtual shifting, as used between Zwift and a
//! trainer that supports it natively (KICKR CORE 2, KICKR v6, KICKR MOVE, …).
//!
//! The trainer exposes the **Zwift custom service**
//! `00000001-19ca-4651-86e5-fa29dcdd09d1` with three characteristics:
//!
//! | Characteristic | Role |
//! |---|---|
//! | `…0003` | `SYNC_RX` — the app writes commands here (write-without-response) |
//! | `…0004` | `SYNC_TX` — the trainer's answers (indicate) |
//! | `…0002` | `ASYNC` — the trainer's live values (notify) |
//!
//! Source of the layout: the reverse engineering in JuergenLeber/SHIFTR
//! (`src/DirConManager.cpp`, functions `processZwiftSyncRequest` and
//! `getZwiftDataValues`), which implements the *trainer* side of this protocol.
//! Everything here is a decoder/encoder for that layout — nothing in this module
//! talks to Bluetooth, so the byte work is unit-testable without hardware.
//!
//! ## Frame layout
//!
//! ```text
//! byte 0  command     0x00 status, 0x04 change request, 0x41 unknown, 0x52 "RideOn"
//! byte 1  subtype     only for command 0x04
//! byte 2  length      number of payload bytes that follow
//! byte 3+ payload     protobuf-ish key/value pairs, values as ULEB128
//! ```
//!
//! Subtypes of a change request (`0x04`):
//!
//! | Subtype | Meaning | Keys |
//! |---|---|---|
//! | `0x18` | ERG mode | `0x00` target power (W) |
//! | `0x22` | SIM mode / inclination | `0x10` grade, hundredths of a percent, bit 0 is the sign |
//! | `0x2A` | SIM mode parameters | `0x10` **gear ratio × 10000**, `0x20` bike weight, `0x28` rider weight |
//!
//! A gear is therefore never sent as a number: Zwift sends the *ratio* (0.75 …
//! 5.49) and the trainer derives the resistance itself.

/// The 24 ratios Zwift offers, in selector order. A trainer set to a "Zwift
/// Cog" drivetrain maps them onto 24 virtual gears.
pub const GEAR_RATIOS: [f64; 24] = [
    0.75, 0.87, 0.99, 1.11, 1.23, 1.38, 1.53, 1.68, 1.86, 2.04, 2.22, 2.40, 2.61, 2.82, 3.03, 3.24,
    3.49, 3.74, 3.99, 4.24, 4.54, 4.84, 5.14, 5.49,
];

/// `SYNC_RX` command bytes.
pub const COMMAND_STATUS: u8 = 0x00;
pub const COMMAND_CHANGE: u8 = 0x04;
pub const COMMAND_RIDE_ON: u8 = 0x52;

/// `SYNC_RX` subtypes of `COMMAND_CHANGE`.
pub const SUBTYPE_ERG: u8 = 0x18;
pub const SUBTYPE_INCLINATION: u8 = 0x22;
pub const SUBTYPE_SIM_PARAMETERS: u8 = 0x2A;

/// Payload keys.
pub const KEY_TARGET_POWER: u8 = 0x00;
pub const KEY_GRADE: u8 = 0x10;
pub const KEY_GEAR_RATIO: u8 = 0x10;
pub const KEY_BIKE_WEIGHT: u8 = 0x20;
pub const KEY_RIDER_WEIGHT: u8 = 0x28;

/// Send this to `SYNC_RX` to open the conversation. Zwift writes "RideOn" plus a
/// version pair; observed variants differ in the last two bytes, so both are
/// offered and the trainer's `SYNC_TX` answer decides which one it accepts.
pub const RIDE_ON_REQUESTS: [[u8; 8]; 2] = [
    [0x52, 0x69, 0x64, 0x65, 0x4F, 0x6E, 0x01, 0x02],
    [0x52, 0x69, 0x64, 0x65, 0x4F, 0x6E, 0x02, 0x00],
];

/// The bare handshake: "RideOn" without its trailing pair.
pub const RIDE_ON: [u8; 6] = [0x52, 0x69, 0x64, 0x65, 0x4F, 0x6E];

/// The two bytes each controller kind answers to, from
/// `OpenBikeControl/bikecontrol` (`ZwiftConstants`): the handshake is
/// `RideOn` **plus** this pair, and the same source says outright that "the
/// header has to be 7 bytes RIDEON + 2" — a bare `RideOn` is the wrong length
/// for the Click v2.
pub const START_CLICK: [u8; 2] = [0x01, 0x03];
pub const START_CLICK_V2: [u8; 2] = [0x02, 0x03];
pub const START_PLAY: [u8; 2] = [0x01, 0x04];

/// The greeting one controller kind wants: `RideOn` + its own trailing pair.
///
/// A Zwift Click v2 stays mute until it is greeted, and the bare six-byte form
/// is what the two shells went silent on.
pub fn start_command(kind: Option<ControllerKind>) -> Vec<u8> {
    let trailer: &[u8] = match kind {
        Some(ControllerKind::ClickV1) => &START_CLICK,
        Some(ControllerKind::ClickV2Left) | Some(ControllerKind::ClickV2Right) => &START_CLICK_V2,
        Some(ControllerKind::Play) => &START_PLAY,
        // The Ride answers to the Click v2 pair as well; anything unknown keeps
        // the bare handshake rather than inventing bytes.
        Some(ControllerKind::Ride) => &START_CLICK_V2,
        Some(ControllerKind::Unknown(_)) | None => &[],
    };
    let mut frame = RIDE_ON.to_vec();
    frame.extend_from_slice(trailer);
    frame
}

/// The keep-alive a Zwift controller needs: command `0x00` with an empty varint
/// field. The working ESP32 reference (`mLihs/Zwift-ClickControls`) sends this
/// every 5 s — without it a Click sleeps after about a minute, and the same
/// project notes it may be what pairs the **second** shell.
pub const INFO_REQUEST: [u8; 3] = [0x00, 0x08, 0x00];

// --------------------------------------------------------- controllers --

/// Zwift's Bluetooth company id, used to identify its controllers.
pub const ZWIFT_COMPANY_ID: u16 = 0x094A;

/// Notification types a Zwift controller sends.
pub const MSG_EMPTY: u8 = 0x15;
pub const MSG_BATTERY: u8 = 0x19;
/// Zwift Click (v1) keypad status.
pub const MSG_CLICK_KEYPAD: u8 = 0x37;
/// Zwift Play keypad status.
pub const MSG_PLAY_KEYPAD: u8 = 0x07;
/// Zwift Ride and the two Click-v2 pucks.
pub const MSG_RIDE_KEYPAD: u8 = 0x23;

/// Which Zwift controller an advertisement is, taken from the first byte of the
/// manufacturer record (company id [`ZWIFT_COMPANY_ID`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerKind {
    /// The single-unit Click with both + and − buttons.
    ClickV1,
    /// The USB-C pair: one puck shifts up.
    ClickV2Right,
    /// … and one shifts down.
    ClickV2Left,
    Play,
    Ride,
    Unknown(u8),
}

impl ControllerKind {
    pub fn from_manufacturer_byte(byte: u8) -> Self {
        match byte {
            0x09 => ControllerKind::ClickV1,
            0x0A => ControllerKind::ClickV2Right,
            0x0B => ControllerKind::ClickV2Left,
            0x02..=0x04 => ControllerKind::Play,
            0x07 | 0x08 => ControllerKind::Ride,
            other => ControllerKind::Unknown(other),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ControllerKind::ClickV1 => "Zwift Click",
            ControllerKind::ClickV2Right => "Zwift Click v2 (right shell)",
            ControllerKind::ClickV2Left => "Zwift Click v2 (left shell)",
            ControllerKind::Play => "Zwift Play",
            ControllerKind::Ride => "Zwift Ride",
            ControllerKind::Unknown(_) => "Zwift controller (unknown type)",
        }
    }

    /// Which shell of a split pair this is — the right one carries the `+`
    /// paddle, the left one the `−`. It describes the **device**, never the
    /// direction of a frame: both shells report both paddles, so the direction
    /// always comes from the button bit ([`RIDE_PADDLE_PLUS`] /
    /// [`RIDE_PADDLE_MINUS`]).
    pub fn shell_side(self) -> Option<i32> {
        match self {
            ControllerKind::ClickV2Right => Some(1),
            ControllerKind::ClickV2Left => Some(-1),
            _ => None,
        }
    }
}

/// The buttons a keypad frame reports as pressed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Keypad {
    /// The `+` button — on a Click v1 the hardcoded one, on a Click v2 the right
    /// paddle.
    pub plus: bool,
    /// The `−` button (left paddle on a Click v2).
    pub minus: bool,
    /// The `B` button of a Click v2 right shell — the one button that works
    /// **without** Zwift's daily unlock. BikeControl remaps it to "shift down"
    /// in its right-side-only mode, so the rider keeps both directions while the
    /// left paddle stays locked.
    pub b: bool,
}

impl Keypad {
    pub fn any(&self) -> bool {
        self.plus || self.minus || self.b
    }
}

/// Anything a Zwift controller sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerMessage {
    /// Nothing happening — the controller sends this while idle.
    Empty,
    Battery(u8),
    Keypad(Keypad),
}

/// The button mask of a Ride / Click-v2 frame is inverted: it arrives with every
/// bit set while nothing is pressed, and a press clears exactly one bit — the
/// same rule OpenBikeControl/bikecontrol uses (`buttonMap & mask ==
/// PlayButtonStatus.ON(0)`).
///
/// Measured with both pucks connected, each paddle pressed on its own:
///
/// | press | idle | pressed | frames from |
/// |---|---|---|---|
/// | `+` | `23 08 FF FF FF FF 0F` | `23 08 FF DF FF FF 0F` | **both** pucks |
/// | `−` | `23 08 FF FF FF FF 0F` | `23 08 FF FD FF FF 0F` | the left puck |
///
/// The direction therefore comes from the **bit**, never from which shell sent
/// the frame: the pair reports the state of both paddles, so one press arrives
/// twice and has to be de-duplicated (see `App::handle`). Reading the direction
/// off the puck's side instead — the first assumption — made a `+` press shift up
/// and down at once and cancelled itself out.
pub const RIDE_PADDLE_PLUS: u64 = 0x1000;
/// The `−` paddle; the left puck is the one that reports it.
pub const RIDE_PADDLE_MINUS: u64 = 0x100;
/// The `B` button of a Click v2 right shell (bit set = not pressed).
pub const RIDE_BUTTON_B: u64 = 0x20;
/// The mask as it arrives with nothing pressed.
pub const RIDE_IDLE_MASK: u64 = 0xFFFF_FFFF;

/// Parse one notification from a Zwift controller.
///
/// The layout is the protobuf schema used by OpenBikeControl/bikecontrol
/// (`prop_public/lib/protocol/zwift.pb.dart`): the first byte is the message
/// type, the rest a protobuf message whose fields are varints. `PlayButtonStatus`
/// is `ON = 0`, `OFF = 1`.
pub fn parse_controller_message(bytes: &[u8]) -> Option<ControllerMessage> {
    let (&kind, payload) = bytes.split_first()?;
    match kind {
        MSG_EMPTY => Some(ControllerMessage::Empty),
        MSG_BATTERY => {
            // The battery message carries the level as a second byte.
            payload
                .get(1)
                .map(|level| ControllerMessage::Battery(*level))
        }
        MSG_CLICK_KEYPAD => {
            // A Click v1 has two buttons and no face buttons.
            let fields = varint_fields(payload)?;
            Some(ControllerMessage::Keypad(Keypad {
                plus: is_on(fields.get(&1)),
                minus: is_on(fields.get(&2)),
                b: false,
            }))
        }
        MSG_RIDE_KEYPAD => {
            let fields = varint_fields(payload)?;
            // Field 1 is the button mask, and it is inverted: the idle frame has
            // every bit set and a press clears one (measured on the right puck).
            let mask = fields.get(&1).copied().unwrap_or(RIDE_IDLE_MASK);
            Some(ControllerMessage::Keypad(Keypad {
                plus: mask & RIDE_PADDLE_PLUS == 0,
                minus: mask & RIDE_PADDLE_MINUS == 0,
                b: mask & RIDE_BUTTON_B == 0,
            }))
        }
        _ => None,
    }
}

/// A protobuf enum field is "pressed" when it is present and equals `ON` (0).
fn is_on(value: Option<&u64>) -> bool {
    matches!(value, Some(0))
}

/// Walk a protobuf message of varint fields, returning field number → value.
/// `None` when a field is malformed; an unknown wire type ends the walk.
fn varint_fields(bytes: &[u8]) -> Option<std::collections::HashMap<u32, u64>> {
    let mut fields = std::collections::HashMap::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let (key, used) = decode_uleb128(&bytes[offset..])?;
        offset += used;
        let field = (key >> 3) as u32;
        let wire_type = key & 0x07;
        if wire_type != 0 {
            // Length-delimited and fixed-width fields are not used by these
            // messages; stop rather than guess.
            return Some(fields);
        }
        let (value, used) = decode_uleb128(&bytes[offset..])?;
        offset += used;
        fields.insert(field, value);
    }
    Some(fields)
}

/// A parsed `SYNC_RX` frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ZwiftFrame {
    pub command: u8,
    pub subtype: Option<u8>,
    /// Key/value pairs in the order they appeared.
    pub values: Vec<(u8, u64)>,
}

impl ZwiftFrame {
    pub fn value(&self, key: u8) -> Option<u64> {
        self.values.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }
}

/// Parse a frame written to `SYNC_RX` — and the same layout as it comes back on
/// `SYNC_TX`, where `0x3E` carries a result code as key `0x08`.
///
/// Returns `None` when a change request is shorter than its own header claims —
/// a malformed frame must not be guessed at.
pub fn parse_sync(bytes: &[u8]) -> Option<ZwiftFrame> {
    if bytes.len() < 2 {
        return None;
    }
    let command = bytes[0];
    let subtype = (command == COMMAND_CHANGE).then(|| bytes[1]);

    // The "RideOn" handshake carries ASCII, not key/value pairs.
    if command == COMMAND_RIDE_ON {
        return Some(ZwiftFrame {
            command,
            subtype: None,
            values: Vec::new(),
        });
    }

    let payload_values = if command == COMMAND_CHANGE {
        if bytes.len() < 3 {
            return None;
        }
        let declared = bytes[2] as usize;
        if bytes.len() < 3 + declared {
            return None;
        }
        // A change request is what we send: it must be complete, key for key.
        walk_values(bytes, 3, 3 + declared)?
    } else {
        // A reply only has to be usable: trailing bytes we cannot read are not a
        // reason to throw the frame away.
        walk_values(bytes, 1, bytes.len()).unwrap_or_default()
    };

    Some(ZwiftFrame {
        command,
        subtype,
        values: payload_values,
    })
}

/// Walk key/value pairs from `start` to `end`; `None` when a key is left without
/// a value or the walk does not land exactly on `end`.
fn walk_values(bytes: &[u8], start: usize, end: usize) -> Option<Vec<(u8, u64)>> {
    let mut values = Vec::new();
    let mut offset = start;
    while offset < end {
        let key = bytes[offset];
        offset += 1;
        let (value, used) = decode_uleb128(&bytes[offset..end])?;
        if used == 0 {
            return None;
        }
        offset += used;
        values.push((key, value));
    }
    (offset == end).then_some(values)
}

/// ULEB128, the variable-length integer encoding used for every value in this
/// protocol.
pub fn encode_uleb128(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            return out;
        }
    }
}

/// Decode one ULEB128 value; returns the value and how many bytes it used.
pub fn decode_uleb128(bytes: &[u8]) -> Option<(u64, usize)> {
    let mut value: u64 = 0;
    for (index, byte) in bytes.iter().enumerate().take(10) {
        value |= u64::from(byte & 0x7F) << (7 * index);
        if byte & 0x80 == 0 {
            return Some((value, index + 1));
        }
    }
    None
}

/// A change request: `0x04 <subtype> <len> <key> <uleb value> …`.
pub fn change_request(subtype: u8, values: &[(u8, u64)]) -> Vec<u8> {
    let mut payload = Vec::new();
    for (key, value) in values {
        payload.push(*key);
        payload.extend_from_slice(&encode_uleb128(*value));
    }
    let mut frame = vec![COMMAND_CHANGE, subtype, payload.len() as u8];
    frame.extend_from_slice(&payload);
    frame
}

/// The gear ratio as it goes on the wire: ×10000, so 1.23 becomes 12300.
pub fn gear_ratio_scaled(ratio: f64) -> u64 {
    (ratio * 10_000.0).round() as u64
}

/// A virtual shift: SIM parameters carrying only the new gear ratio.
pub fn gear_change(scaled_ratio: u64) -> Vec<u8> {
    change_request(SUBTYPE_SIM_PARAMETERS, &[(KEY_GEAR_RATIO, scaled_ratio)])
}

/// The nearest entry of [`GEAR_RATIOS`] to a scaled ratio, as a 1-based gear
/// number — that is what a UI wants to show.
pub fn gear_number(scaled_ratio: u64) -> Option<usize> {
    let ratio = scaled_ratio as f64 / 10_000.0;
    GEAR_RATIOS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - ratio)
                .abs()
                .partial_cmp(&(*b - ratio).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .and_then(|(index, value)| {
            // Only call it a gear when the value really is one of the table's.
            ((*value - ratio).abs() < 0.005).then_some(index + 1)
        })
}

/// The command byte the trainer answers commands with (`SYNC_TX`).
pub const ANSWER_COMMAND: u8 = 0x3E;

/// The trainer's verdict on a command, as it arrives on `SYNC_TX`.
///
/// This is the **only** evidence that a gear change was applied. No channel reports the gear
/// back — not the trainer's telemetry, not the shifting channel — so a trainer that answers
/// "not understood" and one that answers nothing at all look exactly the same from the saddle,
/// and a rider's report ("the gears count, the resistance never changes") cannot be settled
/// without it. Measured on this trainer: `3E 08 00 …` = taken, `3E 08 04 …` = not understood.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Answer {
    /// The result code (key `0x08`), raw — this app does not claim to know them all.
    pub result: Option<u64>,
    /// The trailing flag (key `0x10`).
    pub flag: Option<u64>,
}

impl Answer {
    /// Whether the trainer took what it was told.
    pub fn accepted(&self) -> bool {
        self.result == Some(0)
    }

    /// The line the log carries for one answer.
    pub fn describe(&self) -> String {
        match self.result {
            Some(0) => "accepted".to_string(),
            Some(code) => format!("not accepted (result {code})"),
            None => "answer without a result code".to_string(),
        }
    }
}

/// Parse a `SYNC_TX` frame: the layout of [`parse_sync`], recognised as the trainer's answer.
pub fn parse_answer(bytes: &[u8]) -> Option<Answer> {
    let frame = parse_sync(bytes)?;
    (frame.command == ANSWER_COMMAND).then(|| Answer {
        result: frame.value(0x08),
        flag: frame.value(0x10),
    })
}

/// The values the trainer pushes on `ASYNC`: `0x03`, then key/value pairs with
/// ULEB128 values (0x08 power, 0x10 cadence, the rest unknown).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AsyncValues {
    pub power_w: Option<i64>,
    pub cadence_rpm: Option<i64>,
}

/// Every key/value pair an `ASYNC` frame carries, in order — **including the keys this app does
/// not interpret yet**.
///
/// The unknown ones are the point: the trainer pushes six pairs (measured: `08 10 18 20 28 30`)
/// while only two of them have a name here, and a value that changes when the gear changes is a
/// gear wanting to be found. Reading them by hand out of hex is what makes that a day of guessing.
pub fn async_pairs(bytes: &[u8]) -> Option<Vec<(u8, u64)>> {
    if bytes.first() != Some(&0x03) {
        return None;
    }
    let mut pairs = Vec::new();
    let mut offset = 1;
    while offset < bytes.len() {
        let key = bytes[offset];
        offset += 1;
        let Some((value, used)) = decode_uleb128(&bytes[offset..]) else {
            break;
        };
        offset += used;
        pairs.push((key, value));
    }
    Some(pairs)
}

/// Parse an `ASYNC` notification.
pub fn parse_async(bytes: &[u8]) -> Option<AsyncValues> {
    let pairs = async_pairs(bytes)?;
    let mut result = AsyncValues::default();
    for (key, value) in pairs {
        match key {
            0x08 => result.power_w = Some(value as i64),
            0x10 => result.cadence_rpm = Some(value as i64),
            _ => {}
        }
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 24 ratios of the table, as they go on the wire.
    #[test]
    fn gear_table_scales_to_the_wire_format() {
        assert_eq!(gear_ratio_scaled(0.75), 7_500);
        assert_eq!(gear_ratio_scaled(1.23), 12_300);
        assert_eq!(gear_ratio_scaled(5.49), 54_900);
        assert_eq!(GEAR_RATIOS.len(), 24);
    }

    #[test]
    fn uleb128_round_trips() {
        for value in [0u64, 1, 127, 128, 141, 400, 7500, 51_000, 54_900, 1_000_000] {
            let encoded = encode_uleb128(value);
            assert_eq!(decode_uleb128(&encoded), Some((value, encoded.len())));
        }
    }

    /// Known encodings, written out by hand: 127 fits one byte, 128 needs two.
    #[test]
    fn uleb128_known_bytes() {
        assert_eq!(encode_uleb128(127), vec![0x7F]);
        assert_eq!(encode_uleb128(128), vec![0x80, 0x01]);
        assert_eq!(encode_uleb128(7_500), vec![0xCC, 0x3A]);
        assert_eq!(encode_uleb128(54_900), vec![0xF4, 0xAC, 0x03]);
    }

    /// A frame lifted from SHIFTR's own comment
    /// (`[04 22 09 10 8D 01 18 EC 27 20 90 03]`) — a SIM/grade update.
    #[test]
    fn parse_a_real_inclination_frame() {
        let bytes = [
            0x04, 0x22, 0x09, 0x10, 0x8D, 0x01, 0x18, 0xEC, 0x27, 0x20, 0x90, 0x03,
        ];
        let frame = parse_sync(&bytes).unwrap();
        assert_eq!(frame.command, COMMAND_CHANGE);
        assert_eq!(frame.subtype, Some(SUBTYPE_INCLINATION));
        assert_eq!(frame.value(KEY_GRADE), Some(141));
        // bit 0 of the grade is the sign flag: 141 -> -140 hundredths of a percent
        let grade = frame.value(KEY_GRADE).unwrap();
        assert_eq!(-((grade ^ 0x01) as f64), -140.0);
        assert_eq!(frame.value(0x18), Some(5_100));
        assert_eq!(frame.value(0x20), Some(400));
    }

    /// The frame we send to shift: SIM parameters with only the ratio. 12300
    /// (ratio 1.23) needs two ULEB128 bytes; the one-byte case is added below.
    #[test]
    fn gear_change_frames() {
        assert_eq!(
            gear_change(12_300),
            vec![0x04, 0x2A, 0x03, 0x10, 0x8C, 0x60]
        );
        assert_eq!(gear_change(7_500), vec![0x04, 0x2A, 0x03, 0x10, 0xCC, 0x3A]);
        // A ratio that needs no continuation byte.
        assert_eq!(gear_change(100), vec![0x04, 0x2A, 0x02, 0x10, 0x64]);
    }

    /// A gear change parses back to the ratio it carries.
    #[test]
    fn gear_change_round_trip() {
        for ratio in GEAR_RATIOS {
            let frame = parse_sync(&gear_change(gear_ratio_scaled(ratio))).unwrap();
            assert_eq!(frame.subtype, Some(SUBTYPE_SIM_PARAMETERS));
            assert_eq!(
                frame.value(KEY_GEAR_RATIO),
                Some(gear_ratio_scaled(ratio)),
                "ratio {ratio} did not survive the round trip"
            );
        }
    }

    #[test]
    fn gear_numbers_come_from_the_table() {
        assert_eq!(gear_number(7_500), Some(1));
        assert_eq!(gear_number(12_300), Some(5));
        assert_eq!(gear_number(54_900), Some(24));
        // Not a table entry -> no gear number rather than a wrong one.
        assert_eq!(gear_number(20_000), None);
    }

    /// A frame shorter than its declared length must be rejected.
    #[test]
    fn truncated_frames_are_rejected() {
        assert!(parse_sync(&[0x04, 0x2A, 0x05, 0x10, 0xCC]).is_none());
        assert!(parse_sync(&[0x04]).is_none());
        // A key with no value left.
        assert!(parse_sync(&[0x04, 0x2A, 0x01, 0x10]).is_none());
    }

    /// The controller kinds come from one byte of Zwift's manufacturer record.
    #[test]
    fn controller_kinds_are_read_from_the_manufacturer_byte() {
        assert_eq!(
            ControllerKind::from_manufacturer_byte(0x09),
            ControllerKind::ClickV1
        );
        assert_eq!(
            ControllerKind::from_manufacturer_byte(0x0A),
            ControllerKind::ClickV2Right
        );
        assert_eq!(
            ControllerKind::from_manufacturer_byte(0x0B),
            ControllerKind::ClickV2Left
        );
        assert_eq!(
            ControllerKind::from_manufacturer_byte(0x7F),
            ControllerKind::Unknown(0x7F)
        );
        // The two shells are told apart by the advertisement, but the *side*
        // never decides a shift — that is the button bit's job.
        assert_eq!(ControllerKind::ClickV2Right.shell_side(), Some(1));
        assert_eq!(ControllerKind::ClickV2Left.shell_side(), Some(-1));
        assert_eq!(ControllerKind::ClickV1.shell_side(), None);
    }

    /// Click (v1) keypad frames: field 1 is `+`, field 2 is `−`,
    /// `PlayButtonStatus::ON` is 0 and `OFF` is 1.
    #[test]
    fn click_keypad_frames() {
        let keypad = |bytes: &[u8]| match parse_controller_message(bytes) {
            Some(ControllerMessage::Keypad(keypad)) => keypad,
            other => panic!("expected a keypad frame, got {other:?}"),
        };
        assert_eq!(
            keypad(&[0x37, 0x08, 0x00]),
            Keypad {
                plus: true,
                ..Default::default()
            },
            "0x08 0x00 = field 1 (plus) is ON"
        );
        assert_eq!(
            keypad(&[0x37, 0x08, 0x01]),
            Keypad::default(),
            "the release is the same field with OFF"
        );
        assert_eq!(
            keypad(&[0x37, 0x10, 0x00]),
            Keypad {
                minus: true,
                ..Default::default()
            },
            "0x10 = field 2 (minus)"
        );
        let both = keypad(&[0x37, 0x08, 0x00, 0x10, 0x00]);
        assert!(both.plus && both.minus);
        assert!(both.any());
    }

    /// Ride and Click-v2 frames carry the button mask as field 1, and the bits
    /// are inverted. These are the frames captured from the pucks.
    #[test]
    fn ride_keypad_frames_from_the_real_device() {
        let keypad = |bytes: &[u8]| match parse_controller_message(bytes) {
            Some(ControllerMessage::Keypad(keypad)) => keypad,
            other => panic!("expected a keypad frame, got {other:?}"),
        };
        assert!(
            !keypad(&[0x23, 0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).any(),
            "all bits set is the idle frame"
        );
        let plus = keypad(&[0x23, 0x08, 0xFF, 0xDF, 0xFF, 0xFF, 0x0F]);
        assert!(plus.plus && !plus.minus, "a + press clears 0x1000");
        let minus = keypad(&[0x23, 0x08, 0xFF, 0xFD, 0xFF, 0xFF, 0x0F]);
        assert!(minus.minus && !minus.plus, "a - press clears 0x100");
        // The face buttons of the right shell: `B` is 0x20 (cleared bit 5 of the
        // 32-bit mask), and it is the one button that shifts without Zwift's
        // daily unlock.
        let b = keypad(&[0x23, 0x08, 0xDF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert!(b.b, "a B press clears 0x20");
        assert!(b.any() && !b.plus && !b.minus);
        // A frame that does not carry field 1 is treated as idle, not as a press…
        assert!(!keypad(&[0x23, 0x10, 0x01]).any());
        // … and a frame truncated inside its field is rejected outright.
        assert_eq!(parse_controller_message(&[0x23, 0x08]), None);
    }

    #[test]
    fn battery_and_idle_messages() {
        assert_eq!(
            parse_controller_message(&[0x19, 0x08, 0x64]),
            Some(ControllerMessage::Battery(100))
        );
        assert_eq!(
            parse_controller_message(&[0x15]),
            Some(ControllerMessage::Empty)
        );
        assert_eq!(parse_controller_message(&[]), None);
        assert_eq!(
            parse_controller_message(&[0x7A, 0x01]),
            None,
            "unknown type"
        );
    }

    /// The trainer's own answer frame, exactly as it arrived on `SYNC_TX`:
    /// `3E 08 <result> 10 <flag>`.
    #[test]
    fn parse_the_trainers_reply_frame() {
        let frame = parse_sync(&[0x3E, 0x08, 0x00, 0x10, 0x01]).unwrap();
        assert_eq!(frame.command, 0x3E);
        assert_eq!(frame.subtype, None);
        assert_eq!(frame.value(0x08), Some(0), "result code 0 = fine");
        assert_eq!(frame.value(0x10), Some(1));

        let refused = parse_sync(&[0x3E, 0x08, 0x04, 0x10, 0x01]).unwrap();
        assert_eq!(
            refused.value(0x08),
            Some(4),
            "result code 4 = not understood"
        );
    }

    /// The answer is what makes a gear change verifiable, so both of its outcomes are pinned
    /// here: the frame the trainer really sent, and the refused form.
    #[test]
    fn the_trainers_verdict_is_readable() {
        let ok = parse_answer(&[0x3E, 0x08, 0x00, 0x10, 0x01]).unwrap();
        assert_eq!(ok.result, Some(0));
        assert_eq!(ok.flag, Some(1));
        assert!(ok.accepted());
        assert_eq!(ok.describe(), "accepted");

        let refused = parse_answer(&[0x3E, 0x08, 0x04, 0x10, 0x01]).unwrap();
        assert!(!refused.accepted());
        assert_eq!(refused.describe(), "not accepted (result 4)");

        // A frame that is not an answer is not one — the change requests this app writes share
        // the layout, so the command byte is what tells them apart.
        assert!(parse_answer(&[0x04, 0x22, 0x03, 0x10, 0x20]).is_none());
        assert!(parse_answer(&[0x3E]).is_none());
        // An answer whose result code is missing still parses, and says so instead of lying.
        assert_eq!(
            parse_answer(&[0x3E, 0x10, 0x01]).unwrap().describe(),
            "answer without a result code"
        );
    }

    /// Every controller kind wants `RideOn` plus its own pair — a bare six-byte
    /// frame is what the Click v2 shells answered with silence.
    #[test]
    fn each_controller_kind_gets_its_own_greeting() {
        let ride_on = RIDE_ON.to_vec();
        let mut click = ride_on.clone();
        click.extend_from_slice(&START_CLICK);
        let mut click_v2 = ride_on.clone();
        click_v2.extend_from_slice(&START_CLICK_V2);
        let mut play = ride_on.clone();
        play.extend_from_slice(&START_PLAY);

        assert_eq!(start_command(Some(ControllerKind::ClickV1)), click);
        assert_eq!(start_command(Some(ControllerKind::ClickV2Left)), click_v2);
        assert_eq!(start_command(Some(ControllerKind::ClickV2Right)), click_v2);
        assert_eq!(start_command(Some(ControllerKind::Ride)), click_v2);
        assert_eq!(start_command(Some(ControllerKind::Play)), play);
        // Nothing invented for a kind we do not know.
        assert_eq!(start_command(Some(ControllerKind::Unknown(0x7F))), ride_on);
        assert_eq!(start_command(None), ride_on);
        assert_eq!(
            click_v2,
            vec![0x52, 0x69, 0x64, 0x65, 0x4F, 0x6E, 0x02, 0x03]
        );
    }

    /// The handshake is recognisable as such, with the values left alone.
    #[test]
    fn ride_on_frames_parse_as_commands() {
        for request in RIDE_ON_REQUESTS {
            let frame = parse_sync(&request).unwrap();
            assert_eq!(frame.command, COMMAND_RIDE_ON);
            assert_eq!(frame.subtype, None);
            assert!(frame.values.is_empty());
        }
    }

    /// The unnamed half of the `ASYNC` frame is kept, not dropped: the trainer sends six pairs and
    /// only two are named here, and the gear is exactly the kind of field that hides in the rest.
    #[test]
    fn the_async_frame_keeps_the_pairs_nobody_has_named_yet() {
        // The frame as this trainer really sent it on 2026-10-31 (captured in a ride): six pairs,
        // and only the first two have a name here.
        let raw = [
            0x03, 0x08, 0x00, 0x10, 0x00, 0x18, 0xB0, 0x02, 0x20, 0x00, 0x28, 0x00, 0x30, 0x95,
            0x8F, 0x02,
        ];
        assert_eq!(
            async_pairs(&raw),
            Some(vec![
                (0x08, 0),
                (0x10, 0),
                (0x18, 304),
                (0x20, 0),
                (0x28, 0),
                (0x30, 34709)
            ])
        );
        assert_eq!(parse_async(&raw).unwrap().power_w, Some(0));
        assert!(async_pairs(&[0x02, 0x08, 0x01]).is_none());
    }

    /// The trainer's live values, as SHIFTR emits them
    /// (power 200, cadence 90 -> 0xC8 0x01 / 0x5A).
    #[test]
    fn parse_async_values() {
        let values = parse_async(&[0x03, 0x08, 0xC8, 0x01, 0x10, 0x5A, 0x18, 0x00]).unwrap();
        assert_eq!(values.power_w, Some(200));
        assert_eq!(values.cadence_rpm, Some(90));
        assert_eq!(parse_async(&[0x02, 0x08, 0x01]), None);
    }
}
