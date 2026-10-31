# Configuration

One file: `~/.config/rustbike/config.toml` (or whatever `-c <path>` points at). The app writes
it as a **commented template** on its first start — that file, not this page, is the reference
for every key and its default. This page says what each section is *for*, and which keys a
rider actually changes.

Two rules the file follows:

* **Everything is optional.** Every key may be deleted; the defaults apply.
* **The app writes back only what you changed.** The settings page (`c`) writes the values you
  moved, one line at a time, and leaves every other line — including its comment — exactly as
  it was. A file you point at with `-c` is never created by the app.

## The sections

| Section | What it is for |
| --- | --- |
| `[rider]` | weight, bike weight, height, birth date, sex, FTP, max HR — the numbers used for the power-to-weight display and for estimating max HR when it is 0 |
| `[surface]` + `[surface.crr]` | which surface the ride starts on (`street`/`gravel`/`mtb`), whether the resistance comes from the gradient or from the trainer's own Crr field, and what each surface costs in rolling resistance |
| `[difficulty]` | `scale` multiplies the route's gradient — 0.5 means half the climbs |
| `[trainer]` | the name the app looks for when it scans for the trainer |
| `[trainer.sim]` | what the trainer's own simulation gets: wind and its own Crr |
| `[heartrate]` | the name the app looks for when it scans for the strap |
| `[record]` | `record_gps` — whether the ride file carries positions (off if you would rather not have where you were on disk) |
| `[ui]` | units, text size (`text_scale`), the view a ride is shown in (`view`), the side column's width, `keep_awake`, and the compact HUD's size, transparency and click-through |
| `[paths]` | see below |
| `[strava]` | the client id for the upload that is **not built yet** (M5); nothing reads it beyond storing it |
| `[profile]` | how a route's elevation becomes a gradient: smoothing, the gradient window, the climb thresholds, the 100 m raster |
| `[ride]` | how often the slope is sent (`grade_send_hz`), how fast it ramps, and when the ride auto-pauses (`autopause_kmh`, `autopause_watts`) |
| `[map]` | the map's scale and how many mouse-wheel notches are one zoom step |
| `[tiles]` | where the tiles come from (URL template, user agent, cache directory, timeouts, zoom limits). The default source returns blank tiles above zoom 17 |
| `[ble]` | scan, connect and data timeouts, and how many devices are reconnected |
| `[devices]` | the handlebar remote used as a shifter — see below |
| `[devices.roles]` | which Bluetooth device does which job, by address — see below |
| `[shifting]` | `default_gear`, the trainer's implied wheel (`wheel_m`), your bike's (`bike_m`), the RideOn handshake, which Click shells are used, and what a gear costs (`gear_resistance_pct`) |
| `[nav]` | the navigation view: whether it is the default, its zoom, how far ahead the heading is measured, the tilt, and where the rider sits in the view |
| `[mqtt]` | publishing the ride to a broker, and how Home Assistant finds it — see [Home Assistant](home-assistant.md) |

### `[paths]`

| Key | Meaning |
| --- | --- |
| `data_dir` | where routes and rides live. Default `~/.local/share/rustbike` |
| `import_dir` | what the *Import routes* button on the settings page copies routes from |
| `export_dir` | where a ride's export lands when you ask for one on the end screen |

Three directories, all of them plain files — that is the whole backup story.

### `[shifting]`, the one to look at if the numbers feel wrong

`wheel_m` is **the trainer's implied wheel**: how many metres the trainer pretends one crank
turn covers, gear ratio 1:1. Everything the app says about a gear — the hint while riding,
the m-per-crank-turn line in the log — is a multiple of it, and so is the trainer's own speed
report. The test KICKR works out to 2.72 m; a 700c wheel is closer to 2.10 m. If every gear
feels about a third harder than it should, that number is the reason, not the ride.

### `[devices.roles]`, which device does which job

One line per job, valued with the device's **Bluetooth address**:

| Key | Meaning |
| --- | --- |
| `trainer` | the ride's trainer |
| `strap` | the heart-rate strap |
| `controller` | a Zwift Click puck |

Set on the settings page (*Bluetooth devices*: scan, then press the purpose under the device), and
written one line at a time like every other key. **An assigned device replaces the name search** for
that job — `[trainer] name_match` and `[heartrate] name_match` still decide when nothing is assigned,
which is why every line is empty in the template. An assignment is exclusive: if the assigned device is
not in the scan, that job stays **empty** and the log says which address it is waiting for, rather than
connecting a different device than the one you named. An empty value (or no line at all) means "find it
by name", so a config written before this section existed keeps working untouched.

The address is the thing BlueZ needs to reach a device without searching for it — and it is stable,
while a name is neither unique nor always present (a device that is switched off still has its address,
and the settings page shows it as *not in range*).

### `[devices]`, the handlebar remote

A cheap Bluetooth media remote makes a good shifter: the desktop sees it as a **keyboard**, and the app
reads the same keys out of the kernel.

| Key | Meaning |
| --- | --- |
| `shifter_name` | part of the device name to look for, e.g. `QXS-001`. Empty (the default) = no remote |
| `shifter_up_key` | key code of the harder gear — default `115`, the remote's *volume up* |
| `shifter_down_key` | key code of the easier gear — default `114`, *volume down* |
| `shifter_grab` | hold the device **exclusively** (`EVIOCGRAB`), so the desktop does not turn the volume up at the same time |

The name, not a Bluetooth address: this class of device advertises a **random** address, and its event
node changes with every reconnect, so the app matches a substring of the kernel's name
(`grep -A2 -i qxs /proc/bus/input/devices`) and re-finds it as often as it has to. The settings page's
*Devices* section lists what the kernel offers, learns the two key codes when you press the buttons, and
says whether the device is **ready** — that is, whether the app may read it at all.

Which needs permission, and the rule that grants it should not open every keyboard of the machine:

```sh
echo 'KERNEL=="event*", ATTRS{name}=="QXS-001 Keyboard", TAG+="uaccess"' | \
  sudo tee /etc/udev/rules.d/70-rustbike-remote.rules
sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=input
getfacl -p /dev/input/event20   # must show user:<you>:rw-
```

The event number in `/dev/input/eventNN` changes; the `ATTRS{name}` in the rule is the thing to get
right. Without the rule the app says *not allowed to read …* and nothing shifts — the app never asks for
root.

While the remote is read, and only then, its keys belong to the app: the reader is opened by **Connect**
on the home screen and lives through the whole ride, so the desktop stops seeing them from that moment
(and gets them back on *Disconnect*). A key the config does not name is reported in the log — *pressed
key 163 - no gear is on that key* — which is how the buttons are learned in the first place.

**Naming a remote turns the shells' own hunt off.** The app scans again by itself (three tries, ten
seconds apart, only while nobody is pedalling) when no shifter has reported in — that is how a Click v2
gets caught, since it sleeps until a paddle is tapped — but every one of those scans tears the running
session down. With a remote configured, the shifter is not missing, so the hunt is skipped; the shells
are still connected whenever they *are* in the scan. **Empty `shifter_name` to ride on the pucks alone**,
and wake them (a tap, or a few seconds in the Zwift app, which unlocks them for about a day) before
connecting if you want both.

## Editing it by hand

The file is meant to be edited: the template's comments carry the units and the allowed
values. After a change the app has to be started again — the settings page writes live, a
hand edit is read at startup. If a hand edit breaks the file, the next start says so and
refuses to run rather than guessing; the message names the line and the type it expected.
