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
| `[rider]` | weight, bike weight, height, birth date, sex, FTP, max HR — the numbers used for the power-to-weight display and for estimating max HR when it is 0 — plus `cda_m2` and `max_descent_kmh`, which are what the **speed** is computed from (see [the ride view](views/ride-view.md)) |
| `[surface]` + `[surface.crr]` | which surface the ride starts on (`street`/`gravel`/`mtb`), whether the resistance comes from the gradient or from the trainer's own Crr field, and what each surface costs in rolling resistance |
| `[difficulty]` | `scale` multiplies the route's gradient — 0.5 means half the climbs |
| `[trainer]` | the name the app looks for when it scans for the trainer |
| `[trainer.sim]` | what the trainer's own simulation gets: wind and its own Crr |
| `[heartrate]` | the name the app looks for when it scans for the strap |
| `[record]` | `record_gps` — whether the ride file carries positions (off if you would rather not have where you were on disk) — and `keep_orphan_journals_days`, how long the journal of a ride that was **never saved** is kept before it is deleted at start-up (`0` = keep them forever; see [Getting started](getting-started.md)) |
| `[ui]` | units, text size (`text_scale`), the view a ride is shown in (`view`), the side column's width, `keep_awake`, and the compact HUD's size, transparency and click-through |
| `[paths]` | see below |
| `[strava]` | uploading a ride to Strava — see below |
| `[profile]` | how a route's elevation becomes a gradient: smoothing, the gradient window, the climb thresholds, the 100 m raster |
| `[ride]` | how often the slope is sent (`grade_send_hz`), how fast it ramps, and when the ride auto-pauses (`autopause_kmh`, `autopause_watts`) |
| `[map]` | the map's scale and how many mouse-wheel notches are one zoom step |
| `[tiles]` | where the tiles come from (URL template, user agent, cache directory, timeouts, zoom limits). The default source returns blank tiles above zoom 17 |
| `[ble]` | scan, connect and data timeouts, and how many devices are reconnected |
| `[devices]` | the handlebar remote used as a shifter — see below |
| `[fan]` | a SwitchBot fan that follows the pedalled watts, driven by the app itself — see below |
| `[devices.roles]` | which Bluetooth device does which job, by address — see below |
| `[shifting]` | `default_gear`, the trainer's implied wheel (`wheel_m`), your bike's (`bike_m`), the RideOn handshake, which Click shells are used, and what a gear costs (`gear_resistance_pct`) |
| `[nav]` | the navigation view: whether it is the default, its zoom, how far ahead the heading is measured, the tilt, and where the rider sits in the view |
| `[mqtt]` | publishing the ride to a broker, and how Home Assistant finds it — see [Home Assistant](home-assistant.md) |

### `[paths]`

| Key | Meaning |
| --- | --- |
| `data_dir` | where routes and rides live. Default `~/.local/share/rustbike` |
| `export_dir` | where a ride's export lands when you ask for one on the end screen |

Two directories, and both are plain files — that is the whole backup story. There is no key for the
**import**: the *Import routes* button opens the desktop's own file dialog, and the folder is what that
dialog is for. An `import_dir` left over from an older version is ignored.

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
| `fan` | a SwitchBot fan, switched by the pedalled watts (`[fan]`) |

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

**On macOS that value is not a MAC address, because CoreBluetooth has none.** btleplug reports the same
all-zero address for every peripheral, so the app uses the device's own CoreBluetooth identity (a UUID)
instead — unique on that Mac, and stable for the same device there, but not portable: a line written on
a Mac means nothing on a Linux box, and the other way round. On Linux (and Windows) the line is the
Bluetooth address as before.

### `[fan]`, a fan that follows the watts

A fan is not a device of the ride: it contributes no watts, no heart rate, and it has to be **switchable
off after a ride** whose Bluetooth link is already gone. That is why it is not one of the body's roles and
why the app drives it on a link of its own — read off the same advertisement the settings page shows, then
talked to with the frames SwitchBot's own devices answer to.

Two lines are needed:

1. **assign the fan** on the settings page (*Bluetooth devices* → scan → press **fan** under it). That
   writes `[devices.roles] fan = "AA:BB:…"`, and it is the line that says *which* fan.
2. `[fan]` says *how* it is switched:

```toml
[fan]
enabled = true       # drive the assigned fan at all
hold_secs = 5        # a band has to stand this long before the fan follows it
off_when_idle = true # off when the ride ends, before it starts, and while nobody pedals
curve = [[10, 15], [50, 25], [100, 40], [150, 60], [200, 80], [250, 100]]
```

`curve` is `[watts, percent]` pairs, lowest first: the highest band whose watts are reached wins, below the
first band the fan is off, and above the last band it runs at the last band's speed. All of it is editable on
the settings page (*Fan*: one row per level, `+ level` for one more, `−` to drop one) — which is where a rider
who found the fan too weak while riding hard adds a level instead of editing an array by hand. Those six watt
bands are the ones the Home Assistant automation uses (see
[Home Assistant](home-assistant.md#example-a-fan-that-follows-the-watts-and-the-speed)) — the app has the same
curve inside, for riders who have no Home Assistant at all. The automation's *second* curve, the ridden speed,
is Home Assistant's alone: this section follows the watts.

Three details that make a fan bearable:

* **`hold_secs` damps the wobble.** Watts move every second; a fan that chased them would hum up and down
  for an hour.
* **Only a change is sent.** A band that has not changed is not a command.
* **A pause is not a stop.** Stopping for a drink keeps the airflow; the ride ending, the app quitting and
  a running ride without pedals switch it off.

A rider who dials the speed on the fan's own remote is not fought: the app only speaks when the watts move
him into another band. And **one fan, one owner**: if Home Assistant drives the same fan from the MQTT
topics, switch one of the two off — two controllers taking turns is a fan that stutters, and Home Assistant
also holds the Bluetooth link while it polls, which is exactly what a fan of this app has to be free of.

### `[strava]`, uploading a ride

Registering the API application and getting these values is the manual's [Strava](strava.md) page, step by
step; what is here is what each key does.

The app can hand a finished ride to Strava — one ride at a time, from its row in the ride list
(`h`), after a box that names it. Only the **upload** is used: the permission asked for is
`activity:write`, and no read scope at all, so the app never reads anything back from your account.

Two values come from Strava and have to be entered by hand:

1. Create an API application at <https://www.strava.com/settings/api>. Category **Data Importer**,
   Authorization Callback Domain **`127.0.0.1`**. That gives you a client id and a client secret.
2. Put both into the file — the client secret is a credential, and it lives here and nowhere else:

```toml
[strava]
enabled = true         # offer the API upload in the ride list
client_id = "123456"   # from your API application on Strava's site
client_secret = ""     # the other half of that pair; never committed
redirect_port = 8731   # the local port Strava's redirect comes back to
```

`enabled` is the **API** upload only. With it **off**, the row offers the manual way instead: a ride can be
[handed over by hand](strava.md) — the file appears in the file manager and Strava's upload page opens — which
is exactly the way for somebody who has no API application. The two are alternatives, not two buttons at once.

The upload always marks the activity as **ridden on a trainer** (`strava::TRAINER`) and asks Strava for the
activity type **`VirtualRide`** (`strava::SPORT_TYPE`) — both are constants, not settings: the app is for rides
on a trainer, and a trainer session is what Strava calls a VirtualRide. The file's own `Sport="Biking"` would
become a plain outdoor ride, so the type is sent as the upload's `sport_type` to override it. The type is a
single value, so a ride cannot carry `GravelRide` or `MountainBikeRide` as well; the surface belongs in the
activity's name.

The **settings page** (`c`) has a *Strava* group: it offers the `Upload` switch, names the client id the app
is registered as, and reports the state of the connection — but it neither takes the
client id nor the secret (those are hand-written here, and the secret is never shown) nor touches the token
file.

`redirect_port` only has to be a port that is free on your machine: Strava matches the **domain**
(`127.0.0.1`), not the port, and the listener is open for the few seconds the browser is away.

The first upload asks for permission in the browser and keeps what comes back in
`<data_dir>/strava-token.json` — `0600`, next to your rides, never in this file. An access token lasts six
hours and is renewed automatically; every renewal rotates the refresh token, and the new one is written
down at once. Deleting that file is how you disconnect: the next upload offers the browser again.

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

**A remote that comes back on a new node is picked up again.** The event number is not stable across a
Bluetooth drop and reconnect, so a reader that was opened once would keep reading a handle that no longer
exists — silently, while the row still said *shifter*. It notices the end of its file now, says
`remote: … went away (the device was re-created?) - looking for it again`, and looks the device up again by
name (every two seconds at most, and the home screen repeats the search every five while Connect is up). No
restart is needed, and a lost reader keeps its name in the row but loses the tick.

And a reader is closed with the screen that opened it: the reader waits with a short `poll` rather than
a blocking read, so *Disconnect* ends it — and with it the open node and the **exclusive grab** — in
that moment. Before, the grab lived until the next key press, and a *Connect* straight after a
*Disconnect* was refused by the app's own leftover reader ("held by another process").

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
