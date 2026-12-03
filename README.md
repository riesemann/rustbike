# rustbike

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-on-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/logo-on-light.svg">
  <img alt="rustbike — a bike on an indoor trainer, under a radio wave" src="assets/logo-on-light.svg" width="340">
</picture>

**Your Free Smart Trainer Software**

Ride the routes you actually like — indoors, on your own trainer, without a
subscription. Load a GPX track (last summer's ride, a route you found, or one of
the training sessions that come with the app), and rustbike sends the gradient to
your smart trainer in real time, so the climbs feel like climbs. The map and the
elevation profile move with you, a Bluetooth chest strap feeds in your heart rate,
and when you stop, the ride is on your own disk.

Free, no account, no cloud: routes come from a folder you choose, rides are saved
locally, and nothing leaves the machine unless you press the Strava button
yourself. It talks to a trainer that speaks FTMS (a Wahoo KICKR CORE 2 here),
records to TCX, and offers five views — Map, Distance, Arcade, Glider and Graph — plus a
compact HUD for laying the numbers over a cycling video. Optional extras: a fan
that follows your watts, shifting from a Zwift Click or a handlebar remote, and
rustbike as a device in Home Assistant.

Project website: **[rustbike.com](https://rustbike.com)**.

Target platform is Linux (Wayland/KDE), and the app has been built and ridden on
Windows and macOS as well — the three share the same code.

## What it does

- **Rides your own routes** — load a GPX or TCX track, or one of the sessions that come with the
  app, and the gradient goes to the trainer in real time, so the climbs feel like climbs.
- **Five ways to watch the ride** — Map, Distance, Arcade, Glider and Graph — plus a compact HUD
  for laying the numbers over a cycling video.
- **Records the ride** — heart rate from a Bluetooth strap, a crash-safe journal while you ride,
  and a TCX file plus a summary when you stop.
- **Compares against your best** — a ghost ring on the map and on the profile shows where your
  fastest ride on that route was at the same moment.
- **Uploads to Strava if you want** — from the ride's own row, through the API or by hand, with a
  picture the app draws for it. Nothing leaves the machine otherwise.
- **Plays with your hardware** — shifting from a Zwift Click or a cheap handlebar remote, a fan
  that follows your watts, and rustbike itself as a device in Home Assistant.
- **Free, no account, no cloud** — routes come from a folder you choose and rides stay on your
  own disk.

## Status

**0.16.0** — the first public release. The app is complete for what it set out to do: ride a GPX
route or a built-in session on a smart trainer, watch it in five views or a compact HUD, record it,
compare it against your best, and upload it to Strava on request. It has been ridden on Linux,
Windows and macOS.

The ride path (M1–M3), the screens (M4), Strava (M5) and both new platforms (M6) are in. What each
release added, newest first:

- **0.16.0** — the first public release, and a round of polish: a ride's paused seconds no longer drag its
  averages down, the log counts the slope's answers instead of printing each one, a workout's card draws its
  prescription, and the README became a front page.
- **0.15.0** — `.erg` workouts: a ride asks the trainer to hold a **power target** instead of a
  slope, the prescription is drawn over your own watts in the new **graph** view, and six workouts
  (in percent of your FTP) come with the app.
- **0.14.0** — the settings page became a menu of its groups, and the way out of every page moved
  to the left end of its foot.
- **0.13.0** — the round the eye asked for: stretch numbering in the editor, the chosen yellow from
  one place, a window that fits a small screen, the *Distance* view drawing a real route's own
  shape, and the arcade's sun rising and setting with the gradient.
- **0.10.0 – 0.12.0** — the delivery: every tag is built in CI, a Linux one-line installer came
  first, then Windows and macOS builds, and a route editor for designing a session in the app.

What the app does *not* do — the shifting limits included — is listed under *Known limitations* in
[CHANGELOG.md](CHANGELOG.md#known-limitations), in the newest release's section.

The project is assembled from three proven prototypes:

* `rustbike_kickr` — BLE worker, FTMS telemetry, Zwift virtual shifting.
* `rustbike_egui_map` — map projection/tiles, elevation profile, GPX/TCX parsing.
* `hr-ble-connect` — heart-rate decoding, HRV, reconnect handling.

Milestones (see the project notes in the Obsidian wiki):

* **M0** BLE probe (done in the prototypes)
* **M1** route profile (GPX → smoothed profile, distance bins, climb list) — done
* **M2** ride engine + recorder (TCX output) — done
* **M3** GUI ride view (map, profile, telemetry) — done
* **M4** start/detail/end screens, history, config — done
* **M5** Strava upload — done: through the API, by hand without one, with the ride's picture
* **M6** Windows/macOS builds — done: built in CI, and ridden on both

## Documentation

The manual lives in [`docs/`](docs/) — start at its [index](docs/README.md). The [design
notes](docs/design.md) are the project's own account of how the app works and why, written for
whoever reads the code; the rest of this file is the front page.


* [Design notes](docs/design.md) — how the app works and why: the ride model and its physics, the devices and shifting, the interface, and each view — written for whoever reads the code.
* [Getting started](docs/getting-started.md) — what you need, build, first ride, where the data lives.
* [Installing](docs/installing.md) — per platform: the release's one-line installer and tarball, what the binary
  needs, uninstalling, and building from source. Linux is the one that is built today.
* [Routes](docs/routes.md) — GPX/TCX, the routes directory, the virtual routes (training sessions) and the
  `.erg` workouts that live beside them.
* [Configuration](docs/configuration.md) — the config file, section by section.
* [Home Assistant](docs/home-assistant.md) — rustbike as an MQTT device, a ready-to-paste automation that
  runs a fan from the pedalled watts and the ridden speed (or let rustbike drive a **SwitchBot fan itself**,
  without a hub and without Home Assistant: `[fan]` in
  [Configuration](docs/configuration.md#fan-a-fan-that-follows-the-watts)), and a **blueprint for a lamp that
  glows with them** (`blueprints/automation/rustbike/dynamo.yaml`).
* [Using the app](docs/views/README.md) — the app view by view: home screen, route picker, ride, navigation,
  HUD, history, end of a ride, settings.
* [Troubleshooting](docs/troubleshooting.md) — trainer, strap, shifting, map, HUD.

## Installing

Every tag gets a Linux release (x86_64) built on GitHub's runners, and with it a one-line installer:

```sh
curl --proto '=https' --tlsv1.2 -LsSf \
  https://github.com/riesemann/rustbike/releases/latest/download/rustbike-installer.sh | sh
```

It fetches the archive for the machine it runs on, checks it against the sha256 it carries, and puts
`rustbike` in `~/.local/bin`. If you would rather unpack it yourself, the release also carries the plain
`rustbike-x86_64-unknown-linux-gnu.tar.xz` (the binary plus this README, the changelog and the licence). It is
built on Ubuntu 22.04, so it wants glibc 2.35 or newer. Windows and macOS have had their own artifacts since
0.11.0 — a `.msi`, a `.zip` and a PowerShell installer for Windows, one `.tar.xz` per kind of Mac — so on any
other platform build from source (below). What the binary needs, the installer's environment variables,
uninstalling and the build's own system packages are in **[Installing](docs/installing.md)**.

## Building

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
```

## Running

```sh
cargo run                                # the home screen: pick a route, the surface, start
cargo run -- /path/to/route.gpx          # the ride view (map, profile, telemetry)
cargo run -- --surface mtb route.gpx     # ... with the ride costing what an mtb costs
cargo run -- --probe --grade 3 --gear 8  # headless: connect the trainer, ride, shift
cargo run -- --simulate route.gpx        # headless: write a TCX without hardware
cargo run -- --check route.gpx           # headless: route summary only
cargo run -- --history                   # headless: list the recorded rides
cargo run -- --recompute                 # headless: write every ride again from its journal
cargo run -- --card ride-1794074007      # headless: draw that ride's card (PNG, export folder)
cargo run -- --no-ble --speed 60 route.gpx   # the ride view, no Bluetooth, driving itself
cargo run -- --overlay route.gpx             # the ride opens as a small transparent HUD
cargo run -- --probe --raw --scan 25         # headless: dump every frame, take 25 s to scan
cargo run -- --probe --pucks right           # headless: talk to the right Click shell only
```

Without a route file the window opens on the **home screen**
(see [the home screen](docs/views/home-screen.md)); with one it goes
straight into the ride, which is what every other note here assumes. The config file
(`~/.config/rustbike/config.toml`) is written as a commented template on first start, so
there is a file to edit for the weight, the surface and the paths — every key may be
deleted, the defaults apply either way.

The Click v2 shells are chosen by `[shifting] pucks = "right" | "left" | "both"`
in the config (`right` is the default and the reliable one — see the
[design notes](docs/design.md#shifting-at-the-handlebar)); the
`--pucks` flag overrides it for the probe.

The pucks sleep until a paddle is tapped, so the window's first scan can miss
them: it **scans again by itself** while nobody is pedalling (three tries, ten
seconds apart, logged as "no shifter yet - scanning again"), and `s` rescans at
any time — a scan drops the trainer for a few seconds, which is why the automatic
retry never runs once the pedals are turning. Give the scan more room with
`--scan <seconds>` (honoured by the probe and the window alike; the window
otherwise uses `[ble] scan_timeout_secs`). A shell that BlueZ is already
connecting to on its own answers our connect with `In Progress`; that is waited
out rather than reported, so one slow connection does not cost the ride its
gears. A shell that **is** in the scan is being connected, not searched for
again — the retry is for the one that never advertised, so it cannot tear down a
connect group that is still coming up.

The probe writes every notification it sees with the **device it came from** and
a timestamp, greets each controller with the handshake its kind expects, and
keeps the pucks awake (info request every 5 s). Without a puck it says so in red
rather than letting a rider click into the void.

A **running ride** does the same for its shells — an info request every 5 s and
the full greeting every 30 s, from the moment the shell connects. A Zwift Click
falls asleep after about a minute without one, and a sleeping shell is a ride
without gears; the probe always had this, the ride path did not, which the first
long ride test showed as a link that kept dropping and coming back.

`--no-ble` never touches the radio and drives the ride synthetically, so the window can be exercised
without a trainer and without getting on the bike: the marker walks the route, the profile playhead
follows, and the shifting hint runs through the whole profile. **With `--speed` the ride is driven at
exactly that speed** and no power is simulated for it — the flag is the point, and it is what makes the
comparison recipe in the [design notes](docs/design.md) real. **Without `--speed`** the demo is power-driven instead (a representative
180 W), so it behaves like a ride: slower up a climb, faster down it. Handy for checking the layout — or
for watching the whole route at 60 km/h in a few minutes. Such a ride is **marked** as the app's own in its
sidecar (`RideMeta::simulated`) and the ride list therefore offers no way to Strava for it: the square wears a
lock. A ride ridden on a trainer is not marked, and is unaffected.

### Keys and mouse

Everything the window listens to, and nothing else — the ride starts itself when
the window opens, so there is no "go" key:

```
space    pause / resume. Idle or finished, it starts a new ride (with a fresh
         ride file); a finished ride's banner goes with it
b        on the end screen: Back to the start page (the next thing a rider wants)
h        the ride history, newest first — and Escape gets back out of it
f        fit the route into the map (leaves the navigation view)
n        the navigation view: course up, tilted
r        retry tiles that failed to load
s        rescan for the shifter pucks (they only advertise once tapped)
+  =     one gear harder
-        one gear easier
.  ]     magnify the whole map — no zoom, so the tiles stay as they are
,  [     shrink the whole map
d  D     the ride's rolling resistance: d takes 0.1 % off, D (shift) puts 0.1 % on —
         the "this feels wrong" knob (see [setting it by feel](docs/design.md#setting-it-by-feel)).
         What felt right is written back to
         the config when the ride ends
e        end the ride here: it asks whether to keep it ("save ride?" — the file is written as it
         would be at the finish line), and the end screen comes up with what was ridden
t        the compact HUD and back — a small, borderless, transparent window with the few
         numbers, for laying over something else (see [the compact HUD](docs/views/compact-hud.md))
v        the next view: map → distance → arcade → glider → graph → map (a session with no place
         behind it skips the map)
a        straight to the arcade view — an 80s cabinet's floor of lines, and a sign with the
         kilometre on it every five kilometres (see [the arcade view](docs/views/arcade-view.md))
```

Shifting from the keyboard needs a session (any BLE connection): the gears live
in the app, so `+`/`-` work even without a puck, but `--no-ble` has no session
and no gears. `.`/`,` are unshifted on a German keyboard; `[`/`]` need AltGr
there, which is why they are only the fallback.


## Headless check (no hardware, no window)

```sh
cargo run -- --check /path/to/route.gpx
```

Prints the route summary, the smoothed elevation profile, the detected climbs
and the distance-bin raster.

## Not done yet

* **A German translation, as a second language.** Every word on screen is English today, and so is the code and
  this documentation. A second language means the strings have to leave the code: one table of keys, the
  language in the config, and a test that every key exists in every language — otherwise a screen quietly falls
  back to English in the middle of a sentence. Not started. It is deliberately last of the open items: a
  translation is cheap to add and expensive to keep in sync while the screens are still moving.

## Trademarks

*Zwift and Rouvy are registered trademarks of their respective owners. This project is independent
and not affiliated with, endorsed, or sponsored by them.*

## Credits

The logo was designed by **Gemini** and reworked by **Nico Todesko**.

This app stands on other people's work. These are the projects whose code, protocol notes or documentation it
was built against — read, and where it mattered measured against the real device:

* **[pySwitchbot](https://github.com/sblibs/pySwitchbot)** (MIT) — the SwitchBot frames the fan speaks. It is
  the library Home Assistant's own SwitchBot integration uses, and `[fan]` here is a re-implementation of its
  protocol: the *frames* were copied, never the code, and the round trip was then proven against a real fan.
* **[BikeControl](https://github.com/OpenBikeControl/bikecontrol)** — the answer to why a trainer ignores the
  gear ratios an app sends: it shifts the gear *and* sets the trainer's resistance for it, which is what
  `[shifting] gear_resistance_pct` does here.
* **[kinomap-resistance-bridge](https://github.com/ProxiBlue/kinomap-resistance-bridge)** and
  **[ftms_emu](https://github.com/OevreFlataeker/ftms_emu)** — the FTMS control-point opcodes and the
  simulation parameters behind the slope.
* **[walkers](https://github.com/podusowski/walkers)** — the egui map widget that was weighed and deliberately
  not used: the map here is painted from raw tiles.

## AI disclosure

This software is being developed with the help of AI (Hermes Agent). Code,
review and documentation are produced in an AI-assisted workflow; the design
decisions and the on-hardware verification are the author's.

## License

MIT — see [LICENSE](LICENSE).
