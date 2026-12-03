//! The machine's **own** input devices: a handlebar remote the kernel already understands.
//!
//! The remote measured for this app (a cheap media-button controller, "QXS-001") is a
//! **Classic-Bluetooth HID keyboard**, not a BLE peripheral: it offers AVRCP, Handsfree and
//! HID over BR/EDR and **no** GATT service at all (no `0x1812`), so `btleplug` cannot see a
//! single button of it. The desktop pairs it, `hidp` turns it into an ordinary input device
//! and the kernel hands its key events to whoever reads the event node — which is all that
//! is left for this app to do. [`crate::ble::shift::Shifter`] does not care where a press
//! came from, so a key press is simply a second source beside the Click pucks.
//!
//! What lives here is the half that can be proven without the hardware: the kernel's device
//! list and one `input_event` record, both pure functions over text and bytes.
//!
//! **A device's declared keys are not the keys it sends.** `/proc/bus/input/devices` lists
//! what the HID descriptor *offers* — this remote declares a whole keyboard template
//! (`VOLUMEUP`/`VOLUMEDOWN`/`MUTE`, `PLAYPAUSE`, `NEXTSONG`/`PREVIOUSSONG`, even the arrow
//! keys) while its three buttons are a subset of that. So the two codes that shift are
//! **configured**, not guessed from the declaration, and the log says which code arrived when
//! a configured one never does.

/// Where Linux lists its input devices.
pub const PROC_DEVICES: &str = "/proc/bus/input/devices";

/// Linux key code of the "volume up" media key.
pub const VOLUME_UP: u16 = 115;
/// Linux key code of the "volume down" media key.
pub const VOLUME_DOWN: u16 = 114;

/// One input event record is a `timeval` (16 bytes) plus type, code and value.
pub const EVENT_SIZE: usize = 24;

/// `EV_KEY` — the only event type this module reports.
const EV_KEY: u16 = 0x01;

/// An input device the kernel offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputDevice {
    pub name: String,
    /// The event node's name (`event20`) — the thing to read. `None` for a device the
    /// kernel gives no event node (a pure LED or power-button node, say).
    pub event: Option<String>,
    /// Every key code the device **declares**, in ascending order.
    pub keys: Vec<u16>,
}

impl InputDevice {
    /// The path to read, e.g. `/dev/input/event20`.
    pub fn node(&self) -> Option<String> {
        self.event
            .as_ref()
            .map(|event| format!("/dev/input/{event}"))
    }

    /// Whether the device declares this key code. Necessary, never sufficient: see the
    /// module docs — the declaration is the descriptor's menu, and the firmware picks.
    pub fn declares(&self, code: u16) -> bool {
        self.keys.binary_search(&code).is_ok()
    }
}

/// What the kernel says about one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Released,
    Pressed,
    /// Held: the kernel repeats a key ~every 100 ms while the button stays down.
    ///
    /// It is told apart from a real press because a **press is an edge** here exactly as it
    /// is at the handlebar (measured on the Click pucks: one tap is 3–4 frames). Shifting on
    /// a repeat would turn one hold into a run through the gears.
    Repeat,
}

/// One key event of an input device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub code: u16,
    pub state: KeyState,
}

/// Every input device the kernel lists. Empty where there is no such list (not Linux).
pub fn read() -> Vec<InputDevice> {
    std::fs::read_to_string(PROC_DEVICES)
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// The first device whose name contains `wanted` (case-insensitive), as the config names it.
///
/// A substring, not an equality: the kernel's name for a Bluetooth remote is the device's own
/// (`QXS-001 Keyboard`, with the kernel's ` Keyboard` appended), and a rider writing the config
/// by hand should not have to reproduce that exactly.
pub fn find<'a>(devices: &'a [InputDevice], wanted: &str) -> Option<&'a InputDevice> {
    let needle = wanted.trim().to_lowercase();
    if needle.is_empty() {
        return None;
    }
    devices
        .iter()
        .find(|device| device.name.to_lowercase().contains(&needle))
}

/// Parse `/proc/bus/input/devices`.
///
/// Devices are blank-line separated blocks; a block without a name is not a device.
pub fn parse(text: &str) -> Vec<InputDevice> {
    let mut devices = Vec::new();
    for block in text.split("\n\n") {
        let mut name = None;
        let mut event = None;
        let mut keys = Vec::new();
        for line in block.lines() {
            if let Some(value) = line.strip_prefix("N: Name=") {
                name = Some(value.trim().trim_matches('"').to_string());
            } else if let Some(value) = line.strip_prefix("H: Handlers=") {
                event = value
                    .split_whitespace()
                    .find(|token| token.starts_with("event"))
                    .map(str::to_string);
            } else if let Some(value) = line.strip_prefix("B: KEY=") {
                keys = key_codes(value);
            }
        }
        if let Some(name) = name {
            devices.push(InputDevice { name, event, keys });
        }
    }
    devices
}

/// The key codes in a `B: KEY=` bitmap line.
///
/// The line is a run of 64-bit words in hex, **most significant word first**, with the high
/// word's leading zeros dropped — so the words have to be reversed before a code can be
/// looked up (`ESC` is bit 1 of the *last* word, which is what pins the order), and their
/// number must not be assumed: a keyboard declares ten, a mouse one or two.
fn key_codes(bitmap: &str) -> Vec<u16> {
    let mut codes = Vec::new();
    for (index, word) in bitmap.split_whitespace().rev().enumerate() {
        let Ok(bits) = u64::from_str_radix(word, 16) else {
            continue;
        };
        for bit in 0..64 {
            if bits >> bit & 1 == 1 {
                codes.push((index * 64 + bit) as u16);
            }
        }
    }
    codes
}

/// Which way a key code shifts: `up` is `+1` gear, `down` is `-1`, anything else nothing.
///
/// The two codes come from the config because the buttons of such a remote are whatever its
/// firmware made them — and the whole point of the Device Information in the log is that
/// this is *measured*, not assumed.
pub fn direction(code: u16, up: u16, down: u16) -> Option<i32> {
    if code == up {
        Some(1)
    } else if code == down {
        Some(-1)
    } else {
        None
    }
}

/// Decode one `input_event` record. `None` for every other event type.
pub fn decode_event(record: &[u8]) -> Option<KeyEvent> {
    if record.len() < EVENT_SIZE {
        return None;
    }
    let kind = u16::from_ne_bytes([record[16], record[17]]);
    if kind != EV_KEY {
        return None;
    }
    let code = u16::from_ne_bytes([record[18], record[19]]);
    let value = i32::from_ne_bytes([record[20], record[21], record[22], record[23]]);
    let state = match value {
        0 => KeyState::Released,
        1 => KeyState::Pressed,
        _ => KeyState::Repeat,
    };
    Some(KeyEvent { code, state })
}

/// The device a name points at, open — the one search, used by [`Remote::start`] and by the
/// search a lost reader makes for itself.
///
/// `Err` carries what a rider can act on ([`Readiness`]), never a guess: no such device, no event
/// node, a node this process may not open, a node somebody else holds exclusively.
fn locate(wanted: &str, exclusive: bool) -> Result<(String, String, std::fs::File), Readiness> {
    let devices = read();
    let Some(device) = find(&devices, wanted) else {
        return Err(Readiness::Missing);
    };
    let label = device.name.clone();
    let Some(node) = device.node() else {
        return Err(Readiness::NoNode);
    };
    match open(&node, exclusive) {
        Ok(file) => Ok((label, node, file)),
        Err(err) => Err(classify(&err, &node)),
    }
}

/// Whether a lost remote is due for another look.
fn look_is_due(next_look: Option<std::time::Instant>, now: std::time::Instant) -> bool {
    next_look.is_none_or(|at| now >= at)
}

/// Open one input device, optionally **exclusively**.
///
/// Exclusivity is `EVIOCGRAB`: while it holds, this process is the only one the kernel
/// delivers the device's events to, so the desktop stops seeing the remote's keys — the
/// difference between a shift and a shift that also turns the volume up. The grab ends when
/// the file is closed, which is why the caller keeps it for the whole read loop and not for
/// the length of a call.
///
/// The ioctl is called through a hand-written declaration rather than a new `libc`
/// dependency: it is one call, and the crate's dependency list stays as short as the rest of
/// this app keeps it.
pub fn open(node: &str, exclusive: bool) -> std::io::Result<std::fs::File> {
    let file = std::fs::File::open(node)?;
    if exclusive {
        #[cfg(target_os = "linux")]
        grab::exclusive(&file, true)?;
    }
    Ok(file)
}

/// `EVIOCGRAB` — the two lines of FFI this module needs.
#[cfg(target_os = "linux")]
mod grab {
    use std::os::fd::AsRawFd;

    unsafe extern "C" {
        fn ioctl(
            fd: std::os::raw::c_int,
            request: std::os::raw::c_ulong,
            ...
        ) -> std::os::raw::c_int;
    }

    /// `_IOW('E', 0x90, int)`, as the kernel's `input.h` spells it on the platforms this
    /// app runs on.
    const EVIOCGRAB: std::os::raw::c_ulong = 0x4004_4590;

    /// Take the device, or give it back.
    pub fn exclusive(file: &std::fs::File, on: bool) -> std::io::Result<()> {
        let arg: std::os::raw::c_int = on as std::os::raw::c_int;
        // SAFETY: the fd is open for as long as `file` lives, and `EVIOCGRAB` takes an int.
        let result = unsafe { ioctl(file.as_raw_fd(), EVIOCGRAB, arg) };
        if result < 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Linux errno values this module names, so the app can tell *"you may not"* apart from
/// *"someone else already has it"*. The first is a missing udev rule, the second is usually a
/// second copy of rustbike — and telling a rider to join the `input` group for a device that is
/// merely busy sends them to change their system for nothing (this app's own first wording did
/// exactly that).
const EACCES: i32 = 13;
const EBUSY: i32 = 16;

/// What the configured remote would do **right now**.
///
/// Decided in one place so the settings page and the ride's log cannot disagree about the same
/// device: a page that says "ready" while the ride reports "cannot read" is worse than no
/// display at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    /// No device is configured: the Click pucks are the shifter.
    Off,
    /// Nothing in the kernel's list matches the configured name.
    Missing,
    /// The device is listed but has no event node to read.
    NoNode,
    /// The node exists and this process is not allowed to open it.
    Denied(String),
    /// Another process holds the device **exclusively** — most often a second copy of this app,
    /// because nothing else grabs it.
    Busy(String),
    /// Something else went wrong, in the kernel's own words.
    Refused(String),
    /// Readable, at this node.
    Ready(String),
}

impl Readiness {
    /// Whether the ride would get the device.
    pub fn usable(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    /// The one sentence the page and the log both use. Short on purpose: it sits in the form's
    /// control column, and a line that runs past it takes the page past the window's edge.
    pub fn text(&self) -> String {
        match self {
            Self::Off => "no remote chosen".into(),
            Self::Missing => "not in the kernel's list - is it awake?".into(),
            Self::NoNode => "the device has no event node".into(),
            Self::Denied(node) => {
                format!("not allowed to read {node} - udev `uaccess` or `input` group")
            }
            Self::Busy(node) => format!("{node} is held by another process - a second rustbike?"),
            Self::Refused(reason) => format!("cannot be opened: {reason}"),
            Self::Ready(node) => format!("ready - {node}"),
        }
    }
}

/// What the configured device would do now.
///
/// The exclusivity is **tried and given straight back**: the open is what answers "can this
/// process read it, and does anyone else hold it", and the file is dropped again on the way out,
/// so a page asking the question does not lock the device for the ride that is about to start.
pub fn readiness(devices: &[InputDevice], wanted: &str) -> Readiness {
    if wanted.trim().is_empty() {
        return Readiness::Off;
    }
    let Some(device) = find(devices, wanted) else {
        return Readiness::Missing;
    };
    let Some(node) = device.node() else {
        return Readiness::NoNode;
    };
    match open(&node, true) {
        Ok(file) => {
            drop(file);
            Readiness::Ready(node)
        }
        Err(err) => classify(&err, &node),
    }
}

/// How an open failure is explained — the same wording everywhere.
pub fn classify(err: &std::io::Error, node: &str) -> Readiness {
    match err.raw_os_error() {
        Some(EACCES) => Readiness::Denied(node.to_string()),
        Some(EBUSY) => Readiness::Busy(node.to_string()),
        _ => Readiness::Refused(err.to_string()),
    }
}

/// How long a reader waits for one event before it looks at its stop flag.
///
/// A blocking read has no way of being told to stop: the **file** lives in this thread, so a reader
/// that only returns when the *next* key arrives keeps the device open — and with `shifter_grab`
/// that is its **exclusive** grab. Measured on his QXS-001: after *Disconnect* → *Connect* the
/// shifter stayed grey, because the leftover reader still held the node, and the new one was refused
/// with "held by another process" (which was this very thread). App restart cleared it, as ever.
/// 100 ms is short enough to be invisible in a Disconnect and long enough to cost nothing.
const READER_POLL_MS: std::os::raw::c_int = 100;

/// Start a reader on its own thread — the one place the thread is Linux's, so the three callers
/// (the ride's remote, its re-look, and the settings page's learn button) do not each carry a
/// `cfg` of their own.
///
/// Linux only, like [`follow`]: the reader polls a `/dev/input` node. Everywhere else there is no
/// such node, nothing reaches this, and it answers `None`.
#[cfg(target_os = "linux")]
pub(crate) fn spawn_reader(
    file: std::fs::File,
    events: std::sync::mpsc::Sender<KeyEvent>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Option<std::thread::JoinHandle<()>> {
    Some(std::thread::spawn(move || follow(file, events, stop)))
}

/// See the Linux [`spawn_reader`]: there is no `/dev/input` to poll on this platform, so there is
/// no reader to start.
#[cfg(not(target_os = "linux"))]
pub(crate) fn spawn_reader(
    _file: std::fs::File,
    _events: std::sync::mpsc::Sender<KeyEvent>,
    _stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Option<std::thread::JoinHandle<()>> {
    None
}

/// Read key events off an open device until the device goes away **or the reader is told to stop**.
///
/// On its own thread by design. Two ways out, and both matter: a read error means the device went
/// away (the remote slept, the link dropped — its event node went with it), and `stop` means the
/// [`Remote`] that owns this reader let go of it and the node has to be closed *now* (see
/// [`READER_POLL_MS`]). Dropping the receiver alone is not enough: `send` only fails on the next
/// key press, which may never come.
///
/// Linux only, with the rest of the reader: it polls a `/dev/input` node and reads `input_event`
/// records off it, and a `/dev/input` node is the kernel's own interface.
#[cfg(target_os = "linux")]
pub fn follow(
    mut file: std::fs::File,
    events: std::sync::mpsc::Sender<KeyEvent>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    use std::io::Read;
    use std::sync::atomic::Ordering;

    let fd = std::os::fd::AsRawFd::as_raw_fd(&file);
    let mut record = [0u8; EVENT_SIZE];
    loop {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        match wait_readable(fd, READER_POLL_MS) {
            Ready::Yes => {}
            // The device is gone: the node answers with a hangup or an error instead of data.
            Ready::No => return,
            Ready::Yet => continue,
        }
        if file.read_exact(&mut record).is_err() {
            return;
        }
        if let Some(event) = decode_event(&record)
            && events.send(event).is_err()
        {
            return;
        }
    }
}

/// What `poll` said about one descriptor.
enum Ready {
    /// Data to read.
    Yes,
    /// Nothing within the timeout.
    Yet,
    /// Hung up or in error — the device is gone.
    No,
}

/// Wait up to `timeout_ms` for one descriptor to become readable.
///
/// Linux only, like [`follow`]: it is `poll(2)` on a file descriptor.
#[cfg(target_os = "linux")]
fn wait_readable(fd: std::os::raw::c_int, timeout_ms: std::os::raw::c_int) -> Ready {
    #[repr(C)]
    struct PollFd {
        fd: std::os::raw::c_int,
        events: std::os::raw::c_short,
        revents: std::os::raw::c_short,
    }
    unsafe extern "C" {
        fn poll(
            fds: *mut PollFd,
            nfds: std::os::raw::c_ulong,
            timeout: std::os::raw::c_int,
        ) -> std::os::raw::c_int;
    }
    const POLLIN: std::os::raw::c_short = 0x0001;
    const POLLERR: std::os::raw::c_short = 0x0008;
    const POLLHUP: std::os::raw::c_short = 0x0010;
    const POLLNVAL: std::os::raw::c_short = 0x0020;

    let mut descriptor = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    // SAFETY: one valid `pollfd` for the call, and the fd is open for as long as `file` lives.
    let result = unsafe { poll(&mut descriptor, 1, timeout_ms) };
    if result < 0 {
        // A descriptor that is not pollable cannot be read either.
        return Ready::No;
    }
    if result == 0 {
        return Ready::Yet;
    }
    if descriptor.revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
        return Ready::No;
    }
    Ready::Yes
}

/// The handlebar remote, when the config names one — a device the **kernel** already reads.
///
/// Not every button on the bike arrives over BLE. The remote measured for this app is a
/// Classic-Bluetooth HID keyboard ([`crate::input`] has the measurement), and the app's whole
/// part is to read its key codes and hand the direction to the shifter — exactly what the
/// keyboard's own shift keys do. The device is matched by the **name the kernel gives it**,
/// because its event node moves with every reconnect (`event20` when it was measured).
///
/// A press is an edge here as much as at the handlebar: the kernel repeats a held key about
/// every 100 ms while the button stays down, and shifting on a repeat would run the rider
/// through the gears with their thumb resting on the key. Only `Pressed` shifts.
pub struct Remote {
    /// How the device is called in the log.
    pub label: String,
    events: std::sync::mpsc::Receiver<KeyEvent>,
    up: u16,
    down: u16,
    /// What it takes to find the device again: the name the config gave it and whether the grab
    /// was exclusive.
    ///
    /// A reader that was handed its node **once** cannot survive the device being re-created. A
    /// Bluetooth keyboard that drops and reconnects comes back as a **new** `/dev/input/eventN`:
    /// the old handle fails and the reader thread ends, and nothing said so — the app went on
    /// showing the remote as connected while every paddle press went nowhere, and only a restart
    /// (which enumerates again) brought it back. Measured on his QXS-001.
    wanted: String,
    exclusive: bool,
    /// The reader ended and the device has not been found again yet.
    lost: bool,
    /// When to look again. A look reads `/proc/bus/input/devices`, and the device can be gone for
    /// as long as its radio takes, so this is not free and not every frame.
    next_look: Option<std::time::Instant>,
    /// Set when this `Remote` is let go: the reader thread closes the node with it, and with the
    /// node goes its exclusive grab (see [`READER_POLL_MS`]).
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The thread that is reading. Joined on drop, so a *Connect* right after a *Disconnect* cannot
    /// be refused by the grab this very reader is still holding.
    reader: Option<std::thread::JoinHandle<()>>,
}

/// How often a lost remote is looked for again.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(2);

impl Remote {
    /// Start reading the input device the config names, if it is here.
    ///
    /// `None` when no device is configured — nothing about a ride should change because a
    /// remote happens to be lying on the desk. A device that *is* configured but missing,
    /// unreadable or not grabbable is reported on stdout and nowhere else, which is the honest
    /// place for it: the ride runs (the pucks still shift), and a rider who named a device is
    /// the one who needs to know why its keys do nothing.
    pub fn start(config: &crate::config::Config) -> Option<Self> {
        // The handlebar remote is read out of `/dev/input` — the kernel's input interface, which is
        // Linux's. Elsewhere this says so once, instead of running a search that can only ever come
        // back empty.
        #[cfg(not(target_os = "linux"))]
        {
            if !config.devices.shifter_name.trim().is_empty() {
                println!(
                    "remote: {} is not read here - the handlebar remote is a Linux feature (it reads /dev/input)",
                    config.devices.shifter_name
                );
                return None;
            }
        }
        let wanted = config.devices.shifter_name.trim().to_lowercase();
        if wanted.is_empty() {
            return None;
        }
        let exclusive = config.devices.shifter_grab;
        let (label, node, file) = match locate(&wanted, exclusive) {
            Ok(found) => found,
            Err(readiness) => {
                // Classified, not guessed: a forbidden device and a busy one have different
                // fixes, and the first wording here sent a rider to change their udev setup for a
                // node that a second copy of the app was holding exclusively.
                println!(
                    "remote: {} {}",
                    config.devices.shifter_name,
                    readiness.text()
                );
                return None;
            }
        };
        println!(
            "remote: {label} ({node}){}{} - key {} up, key {} down",
            if exclusive { ", exclusive" } else { ", shared" },
            if exclusive {
                " (the desktop does not see its keys)"
            } else {
                " (the desktop sees its keys too)"
            },
            config.devices.shifter_up_key,
            config.devices.shifter_down_key
        );
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sender, events) = std::sync::mpsc::channel();
        let reader_stop = stop.clone();
        // The reader thread is Linux's, like the reader itself (see [`spawn_reader`]).
        let reader = spawn_reader(file, sender, reader_stop);
        Some(Self {
            label,
            events,
            up: config.devices.shifter_up_key,
            down: config.devices.shifter_down_key,
            wanted,
            exclusive,
            lost: false,
            next_look: None,
            stop,
            reader,
        })
    }

    /// Whether the device this reader was reading is gone.
    ///
    /// The row on the start screen is a claim about shifting, so it must not stay green over a
    /// reader that has ended — that is the state in which every press disappears.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// Look for the device again — at most every [`LOOK_AGAIN`], and only a device the config
    /// named: this is the same search [`Remote::start`] does, with the same classifier.
    fn look_again(&mut self) {
        let now = std::time::Instant::now();
        if !look_is_due(self.next_look, now) {
            return;
        }
        self.next_look = Some(now + LOOK_AGAIN);
        if !self.lost {
            self.lost = true;
            println!(
                "remote: {} went away (the device was re-created?) - looking for it again",
                self.label
            );
        }
        let Ok((label, node, file)) = locate(&self.wanted, self.exclusive) else {
            return;
        };
        let (sender, events) = std::sync::mpsc::channel();
        let reader_stop = self.stop.clone();
        let reader = spawn_reader(file, sender, reader_stop);
        // The thread this one replaces ended by itself (that is how the reader noticed the device
        // was gone), so there is nothing to wait for.
        self.reader = reader;
        println!(
            "remote: {label} ({node}) is back - key {} up, key {} down",
            self.up, self.down
        );
        self.label = label;
        self.events = events;
        self.lost = false;
        self.next_look = None;
    }

    /// The direction the remote asked for since the last frame, if any.
    ///
    /// Drains the channel, so one frame sees each press once, and only the **edges** count.
    /// A code that is neither of the two configured ones is said out loud once: a remote whose
    /// buttons send a code nobody expected must not look like a remote that is dead.
    pub fn direction(&mut self) -> Option<i32> {
        let mut asked = None;
        loop {
            match self.events.try_recv() {
                Ok(event) => {
                    if event.state != KeyState::Pressed {
                        continue;
                    }
                    match direction(event.code, self.up, self.down) {
                        Some(direction) => asked = Some(direction),
                        None => println!(
                            "remote: {} pressed key {} - no gear is on that key",
                            self.label, event.code
                        ),
                    }
                }
                // The reader thread ended: the device it was reading is gone (or the handle
                // died with it). That is exactly the moment nobody used to notice.
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.look_again();
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
            }
        }
        asked
    }
}

impl Drop for Remote {
    /// Let the reader go — and **wait for it**.
    ///
    /// The file lives on the reader's thread, so dropping the receiver alone only ends its loop when
    /// the next key arrives (which may never come): the node would stay open, and with `shifter_grab`
    /// its **exclusive** grab would stay with it. *Disconnect* → *Connect* then failed with "held by
    /// another process" — the process being this one — and the shifter row stayed grey until the app
    /// was restarted ("wird der Shifter nach disconnect nicht grün angezeigt/verbunden"). The wait is
    /// at most one [`READER_POLL_MS`].
    fn drop(&mut self) {
        use std::sync::atomic::Ordering;

        self.stop.store(true, Ordering::Relaxed);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Config;

    /// A block of the shape the kernel writes for the remote into `/proc/bus/input/devices`, with the
    /// addresses replaced by placeholders — the real block is the rider's own device.
    const REMOTE: &str = "\
I: Bus=0005 Vendor=05d6 Product=000a Version=0240
N: Name=\"QXS-001 Keyboard\"
P: Phys=11:22:33:44:55:66
S: Sysfs=/devices/virtual/misc/uhid/0005:05D6:000A.0009/input/input34
U: Uniq=12:34:56:78:9a:bc
H: Handlers=sysrq kbd leds event20 
B: PROP=0
B: EV=12001f
B: KEY=3f00733fff 0 0 483ffff17aff32d bfd4444600000000 1 130ff38b17d000 677bfad9415fed 619ed69200004400 140040030000002
B: REL=1040
B: ABS=100000000
B: MSC=10
B: LED=1f
";

    /// A real device with a shorter key map: three words, and the order they are printed in
    /// is what the parse has to undo (`KEY_POWER` = 116 = bit 52 of the *middle* word).
    const POWER: &str = "\
I: Bus=0019 Vendor=0000 Product=0001 Version=0000
N: Name=\"Power Button\"
P: Phys=PNP0C0C/button/input0
S: Sysfs=/devices/platform/PNP0C0C:00/input/input0
U: Uniq=
H: Handlers=kbd event0 
B: PROP=0
B: EV=3
B: KEY=8000 10000000000000 0
";

    /// … and one with **no** key line at all (a real device: the PC speaker).
    const SPEAKER: &str = "\
I: Bus=0010 Vendor=001f Product=0001 Version=0100
N: Name=\"PC Speaker\"
P: Phys=isa0061/input0
S: Sysfs=/devices/platform/pcspkr/input/input21
U: Uniq=
H: Handlers=kbd event4 
B: PROP=0
B: EV=40001
B: SND=6
";

    #[test]
    fn a_device_is_its_name_its_event_node_and_its_keys() {
        let devices = parse(&format!("{REMOTE}\n{POWER}\n{SPEAKER}"));
        assert_eq!(devices.len(), 3);

        let remote = &devices[0];
        assert_eq!(remote.name, "QXS-001 Keyboard");
        assert_eq!(remote.event.as_deref(), Some("event20"));
        assert_eq!(remote.node().as_deref(), Some("/dev/input/event20"));

        // 116 = KEY_POWER, 143 = KEY_WAKEUP on a three-word map.
        assert_eq!(devices[1].keys, vec![116, 143]);
        assert_eq!(devices[1].event.as_deref(), Some("event0"));

        assert!(devices[2].keys.is_empty());
        assert_eq!(devices[2].event.as_deref(), Some("event4"));
    }

    #[test]
    fn a_block_without_a_name_is_not_a_device() {
        assert!(parse("I: Bus=0005\nB: KEY=1\n\n").is_empty());
    }

    #[test]
    fn the_bitmap_is_read_least_significant_word_first() {
        // The order is the whole risk in this parse: reading the words the way they are
        // printed shifts every code by a word, and the keyboard template still decodes to
        // plausible keys (the same trap as Indoor Bike Data's inverted "more data" bit).
        let remote = &parse(REMOTE)[0];
        for code in [1, 28, 103, 108, 113, VOLUME_DOWN, VOLUME_UP, 163, 164, 165] {
            assert!(remote.declares(code), "code {code} should be declared");
        }
        for code in [57, 183, 184] {
            assert!(!remote.declares(code), "code {code} should not be declared");
        }
        assert!(remote.keys.windows(2).all(|pair| pair[0] < pair[1]));
    }

    /// One `input_event` record as the kernel writes it (native layout, 24 bytes).
    fn record(kind: u16, code: u16, value: i32) -> [u8; EVENT_SIZE] {
        let mut bytes = [0u8; EVENT_SIZE];
        bytes[16..18].copy_from_slice(&kind.to_ne_bytes());
        bytes[18..20].copy_from_slice(&code.to_ne_bytes());
        bytes[20..24].copy_from_slice(&value.to_ne_bytes());
        bytes
    }

    #[test]
    fn a_record_is_a_key_its_state_and_nothing_else() {
        assert_eq!(
            decode_event(&record(EV_KEY, VOLUME_UP, 1)),
            Some(KeyEvent {
                code: VOLUME_UP,
                state: KeyState::Pressed
            })
        );
        assert_eq!(
            decode_event(&record(EV_KEY, VOLUME_UP, 0)),
            Some(KeyEvent {
                code: VOLUME_UP,
                state: KeyState::Released
            })
        );
        // 2 is the kernel's autorepeat: held, not a new press.
        assert_eq!(
            decode_event(&record(EV_KEY, VOLUME_UP, 2)),
            Some(KeyEvent {
                code: VOLUME_UP,
                state: KeyState::Repeat
            })
        );
        // A relative move is not a key, and a short read is not an event.
        assert_eq!(decode_event(&record(0x02, 0, 1)), None);
        assert_eq!(decode_event(&[0u8; 8]), None);
    }

    #[test]
    fn the_direction_comes_from_the_configured_codes() {
        assert_eq!(direction(VOLUME_UP, VOLUME_UP, VOLUME_DOWN), Some(1));
        assert_eq!(direction(VOLUME_DOWN, VOLUME_UP, VOLUME_DOWN), Some(-1));
        assert_eq!(direction(113, VOLUME_UP, VOLUME_DOWN), None);
        // Re-using one code for both directions is nonsense, but not a panic.
        assert_eq!(direction(VOLUME_UP, VOLUME_UP, VOLUME_UP), Some(1));
    }

    /// The two failures a rider actually hits are told apart, because their fixes are different
    /// things: a missing permission is a udev rule, and a busy device is (in practice) a second
    /// copy of this app still holding it.
    #[test]
    fn a_node_that_will_not_open_says_which_kind_of_trouble_it_is() {
        let dir = std::env::temp_dir().join(format!("rustbike-readiness-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");

        // A plain file: neither denied nor busy, and the kernel's own words are kept.
        let plain = dir.join("plain");
        std::fs::write(&plain, b"x").expect("plain file");
        let refused = classify(
            &open(plain.to_str().unwrap(), true).expect_err("not an input device"),
            "/dev/input/event0",
        );
        assert!(matches!(refused, Readiness::Refused(_)), "{refused:?}");
        assert!(
            refused.text().starts_with("cannot be opened"),
            "{}",
            refused.text()
        );

        // A file this process may not read at all. Making it unreadable is a `chmod`, which only
        // unix has — so this half of the test is unix's, and the rest of it still runs everywhere.
        #[cfg(unix)]
        {
            let secret = dir.join("secret");
            std::fs::write(&secret, b"x").expect("write");
            let mut perms = std::fs::metadata(&secret).expect("stat").permissions();
            std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o000);
            std::fs::set_permissions(&secret, perms).expect("chmod");
            let denied = classify(
                &open(secret.to_str().unwrap(), false).expect_err("no read permission"),
                "/dev/input/event20",
            );
            assert_eq!(denied, Readiness::Denied("/dev/input/event20".into()));
            assert!(
                denied.text().contains("udev"),
                "the sentence has to name the fix: {}",
                denied.text()
            );
        }

        // And a device that is simply not there is not an error at all — it is the state a
        // sleeping remote is in.
        let devices = parse(REMOTE);
        assert_eq!(readiness(&devices, ""), Readiness::Off);
        assert_eq!(readiness(&devices, "other remote"), Readiness::Missing);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// The grab is an ioctl, and an ioctl that silently did nothing would look exactly like a
    /// working one until the rider's volume moved. A regular file is not an input device, so the
    /// kernel refuses it — which is the proof that the call arrives at all.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_exclusive_open_really_asks_the_kernel() {
        let dir = std::env::temp_dir().join(format!("rustbike-input-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let path = dir.join("not-a-device");
        std::fs::write(&path, b"x").expect("plain file");
        let name = path.to_str().expect("utf-8 path");

        open(name, false).expect("a plain open works");
        assert!(
            open(name, true).is_err(),
            "EVIOCGRAB has to reach the kernel and be refused here"
        );
        assert!(open("/dev/input/rustbike-not-a-device", false).is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_device_is_found_by_a_part_of_its_name() {
        let devices = parse(&format!("{REMOTE}\n{POWER}"));
        assert_eq!(
            find(&devices, "QXS-001").map(|d| d.name.as_str()),
            Some("QXS-001 Keyboard")
        );
        assert_eq!(
            find(&devices, "qxs").map(|d| d.name.as_str()),
            Some("QXS-001 Keyboard")
        );
        // The name the *kernel* adds (" Keyboard") must not have to be typed out.
        assert_eq!(
            find(&devices, "qxs-001 keyboard").map(|d| d.name.as_str()),
            Some("QXS-001 Keyboard")
        );
        assert!(
            find(&devices, "  ").is_none(),
            "an empty name finds nothing"
        );
        assert!(find(&devices, "no such remote").is_none());
    }

    #[test]
    fn reading_the_machine_lists_this_machines_devices() {
        // Not an assertion about the hardware: `read()` has to survive a missing file
        // (another platform, a sandbox) and every device it lists has a name.
        for device in read() {
            assert!(!device.name.is_empty());
        }
    }

    /// The remote is a keyboard to the kernel, so **its repeats are not presses**: the kernel
    /// repeats a held key about every 100 ms, and shifting on a repeat would run the rider through
    /// the gears with their thumb resting on the button — the same rule the puck frames are held to.
    #[test]
    fn the_remote_shifts_on_a_press_and_not_on_the_repeat() {
        use crate::input::KeyState::{Pressed, Released, Repeat};

        let (sender, events) = std::sync::mpsc::channel();
        let mut remote = Remote {
            label: "QXS-001 Keyboard".into(),
            events,
            up: crate::input::VOLUME_UP,
            down: crate::input::VOLUME_DOWN,
            wanted: "qxs-001".into(),
            exclusive: false,
            lost: false,
            next_look: None,
            stop: Default::default(),
            reader: None,
        };
        let press = |code, state| crate::input::KeyEvent { code, state };

        sender
            .send(press(crate::input::VOLUME_UP, Pressed))
            .unwrap();
        assert_eq!(remote.direction(), Some(1), "a press shifts up");
        assert_eq!(remote.direction(), None, "and only once");

        sender.send(press(crate::input::VOLUME_UP, Repeat)).unwrap();
        assert_eq!(remote.direction(), None, "a held key is the same press");

        sender
            .send(press(crate::input::VOLUME_UP, Released))
            .unwrap();
        assert_eq!(remote.direction(), None, "letting go shifts nothing");

        sender
            .send(press(crate::input::VOLUME_DOWN, Pressed))
            .unwrap();
        assert_eq!(remote.direction(), Some(-1), "the other key shifts down");

        // A button that is not a gear is not a gear: the remote sends five codes, and only the two
        // the config names may touch the shifting.
        sender.send(press(164, Pressed)).unwrap();
        assert_eq!(remote.direction(), None, "play/pause is not a gear");

        // Several presses in one frame's worth: the last one wins, and the queue is drained (a
        // channel that is only read once per press would keep handing the same direction back).
        sender
            .send(press(crate::input::VOLUME_UP, Pressed))
            .unwrap();
        sender
            .send(press(crate::input::VOLUME_UP, Released))
            .unwrap();
        sender
            .send(press(crate::input::VOLUME_DOWN, Pressed))
            .unwrap();
        assert_eq!(remote.direction(), Some(-1));
        assert_eq!(remote.direction(), None, "the queue is empty again");
    }

    /// A reader whose device went away is noticed — and it does not eat a press that is still in
    /// the queue. That is the defect his ride found: the reader ended silently, the row stayed
    /// green, and only a restart brought the device back.
    #[test]
    fn a_reader_whose_device_went_away_is_seen_and_looked_for_again() {
        let (sender, events) = std::sync::mpsc::channel();
        let mut remote = Remote {
            label: "QXS-001 Keyboard".into(),
            events,
            up: crate::input::VOLUME_UP,
            down: crate::input::VOLUME_DOWN,
            // Nothing in this machine matches, so the look-again cannot come back: the assertion
            // is about noticing the end, not about a device being here.
            wanted: "a remote this test does not have".into(),
            exclusive: false,
            lost: false,
            next_look: None,
            stop: Default::default(),
            reader: None,
        };
        sender
            .send(crate::input::KeyEvent {
                code: crate::input::VOLUME_UP,
                state: crate::input::KeyState::Pressed,
            })
            .unwrap();
        drop(sender);

        assert_eq!(
            remote.direction(),
            Some(1),
            "the press that was still queued still counts"
        );
        assert!(remote.lost(), "and the end of the reader is noticed");
        assert!(
            remote.next_look.is_some(),
            "the next look is scheduled, not run on every frame"
        );
        // Still lost, and still nothing to press: the second frame does not report the same end
        // again (the line is printed once) and does not panic on a dead channel.
        assert_eq!(remote.direction(), None);
        assert!(remote.lost());
    }

    /// A look is not free: it reads the kernel's device list. Twice a second is enough for a
    /// device whose radio takes seconds to come back — every frame is not.
    #[test]
    fn the_look_for_a_lost_remote_is_rate_limited() {
        let now = std::time::Instant::now();
        assert!(
            crate::input::look_is_due(None, now),
            "a reader that has not looked yet is due"
        );
        assert!(
            !crate::input::look_is_due(Some(now + std::time::Duration::from_secs(1)), now),
            "a look that is still ahead is not due"
        );
        assert!(
            crate::input::look_is_due(Some(now), now),
            "the moment it was scheduled for is due"
        );
    }

    /// A reader that is let go must close its node **now** — otherwise its exclusive grab outlives the
    /// reader, and the next *Connect* is refused by it ("held by another process", its own). The drop
    /// waits for the thread, so this test can assert the thread really ended.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_dropped_remote_ends_its_reader_thread() {
        use std::os::fd::FromRawFd;

        unsafe extern "C" {
            fn pipe(fds: *mut std::os::raw::c_int) -> std::os::raw::c_int;
        }
        let mut fds = [0 as std::os::raw::c_int; 2];
        // SAFETY: two integers for two descriptors, as `pipe(2)` fills them.
        assert_eq!(unsafe { pipe(fds.as_mut_ptr()) }, 0);
        let read = unsafe { std::fs::File::from_raw_fd(fds[0]) };
        // The far end stays open: nothing is ever written, so the reader sits in its wait — the state
        // a real reader is in when the rider presses *Disconnect*.
        let _write = unsafe { std::fs::File::from_raw_fd(fds[1]) };

        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (sender, events) = std::sync::mpsc::channel();
        let (ended, ended_rx) = std::sync::mpsc::channel();
        let reader_stop = stop.clone();
        let reader = std::thread::spawn(move || {
            crate::input::follow(read, sender, reader_stop);
            let _ = ended.send(());
        });

        let remote = Remote {
            label: "QXS-001 Keyboard".into(),
            events,
            up: crate::input::VOLUME_UP,
            down: crate::input::VOLUME_DOWN,
            wanted: "qxs-001".into(),
            exclusive: true,
            lost: false,
            next_look: None,
            stop,
            reader: Some(reader),
        };
        drop(remote);
        assert!(
            ended_rx.try_recv().is_ok(),
            "the drop waited for the reader: its node (and its grab) is closed with it"
        );
    }

    /// The wait a reader does, on a pipe standing in for a device: nothing yet is *not* a hangup, and
    /// a hangup is not "nothing yet" — one means keep waiting, the other means the device is gone.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_reader_waits_and_notices_a_device_that_hangs_up() {
        use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};

        unsafe extern "C" {
            fn pipe(fds: *mut std::os::raw::c_int) -> std::os::raw::c_int;
        }
        let mut fds = [0 as std::os::raw::c_int; 2];
        // SAFETY: two integers for two descriptors, as `pipe(2)` fills them.
        assert_eq!(unsafe { pipe(fds.as_mut_ptr()) }, 0);
        let read = unsafe { std::fs::File::from_raw_fd(fds[0]) };
        let write = unsafe { std::fs::File::from_raw_fd(fds[1]) };

        assert!(
            matches!(
                crate::input::wait_readable(read.as_raw_fd(), 20),
                Ready::Yet
            ),
            "nothing written: the reader keeps waiting"
        );
        drop(write);
        assert!(
            matches!(crate::input::wait_readable(read.as_raw_fd(), 20), Ready::No),
            "the far end went away: that is a hangup, not a timeout"
        );
        let _ = read.into_raw_fd();
    }

    /// Off unless a device is named: a ride must not change because a remote is lying on the desk.
    #[test]
    fn no_remote_is_started_without_a_name() {
        assert!(Remote::start(&Config::default()).is_none());
        assert!(Config::default().devices.shifter_name.is_empty());
    }
}
