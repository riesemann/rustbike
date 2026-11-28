# rustbike

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo-on-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="assets/logo-on-light.svg">
  <img alt="rustbike — a bike on an indoor trainer, under a radio wave" src="assets/logo-on-light.svg" width="340">
</picture>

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

Target platform for v1 is Linux (Wayland/KDE); Windows and macOS share the same
code and only need a build/test pass.

## Status

**0.15.0** — the ride path (M1–M3), the M4 surface and the **hardware side** are in: the recorder with its
summary and end screen, the history list, the best-time comparison with the reference
marker on the map, the home screen (route library, import, the surface **and the view**
the ride is watched in, **training profiles** — virtual sessions that need no shifting — and
**workouts** (`.erg` files from a training platform, ridden to a power target instead of a slope),
and a settings page for the constants), the five views (**Map**, **Distance**, **Arcade**,
**Glider** and **Graph**), the **compact HUD** for laying over a video, and the devices themselves:
a **Connect** button that wakes the trainer, the strap and the shifter when the rider says so
(picking a route does not), one **handlebar media remote** read out of the kernel as a
second shifter, a **Bluetooth devices** list that assigns a device to a job by its address
(nearest first), a **gear sent as resistance** — this trainer ignores the ratios an app
sends — a connection that **outlives the ride**, so the next route starts on the same
links, and a **fan that follows the watts**: a SwitchBot fan the app drives itself over a
link of its own, with the levels of the Home Assistant automation editable on the settings
page and the fan's state in the connection column — no hub, no account, no cloud.
Verified on one bike: a full ride of 33:46 over the whole route, 1358 accepted slope
updates, shifting used all the way through, and a fan asked for 100 % and then 30 % that
answered both. **M5 is in as well** — a finished ride goes up to Strava from its own row in the archive
(there is no read permission, by design), it can be given a **picture of itself** to hang on the activity
by hand, and a ride can be handed over **without any API application at all** — see *Uploading a ride to
Strava* below; **0.10.0 brings the delivery**: every tag is built in CI and gets a Linux release with a
one-line installer (see *Installing* above), and a **route editor** — a virtual session is designed in the
app, in its own picture, instead of written into a file. **0.10.1 adds nothing to the app**: it writes down what
it does *not* do — one such list per release, the newest one being the current one. **0.10.2 is a security
patch**: the TLS stack behind the Strava upload (`rustls`, arriving through `ureq`) moves to 0.23.46, where the
four advisories against 0.23.45 are fixed. **0.11.0 builds for Windows and macOS**: the release carries an
`.msi`, a `.zip` and a PowerShell installer for Windows, and one `.tar.xz` per kind of Mac. **0.11.1 is what the
first Mac run asked for**: the archive unpacks and the app opens there (unsigned, so the first launch is a
right-click → *Open* or `xattr -d com.apple.quarantine`), and its Bluetooth list — which could only ever hold one
device, and could not assign any of them — is fixed; a line in `[devices.roles]` on a Mac is that Mac's own name
for the device now, and means nothing on Linux or Windows. **0.12.0 gives the Windows installer something to
click**: the Start menu now holds *rustbike* and *Uninstall rustbike*, and the first Windows run — the window
opens, and the trainer, the strap, the fan and the Zwift Click are all found — is what the install guide
describes. **0.13.0 is the round his own eyes asked for**: the stretch editor counts its stretches — the number
sits on the handle that ends each one — and its two number fields keep their width instead of moving under the
hand that drags them; a chip is exactly the size of a switch on the settings page, and the difficulty slider
beside it is that page's slider; the gear closes the telemetry row at its right end; the mark heads the
connection column, which is 50 points wider; the chosen yellow is `#FBBA00` from one place instead of five
copies, a window bigger than the screen is made to fit it (that is what hid the foot on a small Mac), and the
*Distance* view draws a real route's own shape instead of a bar through it — a route with a place behind it is
not a straight line. In the arcade the sun sets on a climb and rises on a descent, its sunset bars are cut to the
disc instead of hanging in the sky, and a triangle now stands on **both** sides of the road as a gate the rider
rides through. **0.14.0 is the round the settings page asked for**: its ten groups stand as a menu on the
left with one group's form beside them, the group's name is the heading over its options, and the way out of
every page moved to the left end of its foot — the home screen, both pickers, the ride list, the editor and
the end screen all read the way out first and what the page itself does at the right; the route editor also
asks before it drops a changed draft. **0.15.0 is the round of the prescriptions**: an `.erg` workout is a ride
of its own — the trainer is asked to hold a **power target** instead of a slope, the prescription is drawn over
the ride's own watts in the new **graph** view, and a workout is a list of its own with the prescription as its
picture; six workouts written in percent of FTP come with the app, and a workout ride keeps the prescription it
was ridden to in its own files, so picking that row out of the archive rides that workout again. What the app
does *not* do — the shifting line included — is listed
under *Known limitations* in [CHANGELOG.md](CHANGELOG.md#known-limitations), in the newest release's section.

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
* **M6** Windows/macOS builds

## Documentation

The user manual lives in [`docs/`](docs/) — start at its [index](docs/README.md). The rest of
this file is not a manual: it is the project's own account of how the app works and why, written
for whoever reads the code.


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

Without a route file the window opens on the **home screen** (below); with one it goes
straight into the ride, which is what every other note here assumes. The config file
(`~/.config/rustbike/config.toml`) is written as a commented template on first start, so
there is a file to edit for the weight, the surface and the paths — every key may be
deleted, the defaults apply either way.

The Click v2 shells are chosen by `[shifting] pucks = "right" | "left" | "both"`
in the config (`right` is the default and the reliable one, see below); the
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
comparison recipe below real. **Without `--speed`** the demo is power-driven instead (a representative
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
         the "this feels wrong" knob, see below. What felt right is written back to
         the config when the ride ends
e        end the ride here: it asks whether to keep it ("save ride?" — the file is written as it
         would be at the finish line), and the end screen comes up with what was ridden
t        the compact HUD and back — a small, borderless, transparent window with the few
         numbers, for laying over something else (see "A HUD over a video")
v        the next view: map → distance → arcade → glider → graph → map (a session with no place
         behind it skips the map)
a        straight to the arcade view — an 80s cabinet's floor of lines, and a sign with the
         kilometre on it every five kilometres (see "The arcade view")
```

Shifting from the keyboard needs a session (any BLE connection): the gears live
in the app, so `+`/`-` work even without a puck, but `--no-ble` has no session
and no gears. `.`/`,` are unshifted on a German keyboard; `[`/`]` need AltGr
there, which is why they are only the fallback.

### One small line in the foot

Every screen keeps the same small print in its foot: its own **state** — that something is unsaved, what a
capture took, which file could not be read — and a fault in the colour a fault is written in. One size
(`FOOTNOTE_PT`, ten points before the rider's own scaling), one corner, and smaller than anything the
screen lists: it is the state of a
screen, not its content. A status line is what a screen says about *itself*; a box (below) is a screen
asking **you** something, and the two are deliberately not the same thing — which is also why an answer
to a keystroke (a save that wrote which keys, and where) is a box and not a line here.

The strip carries the page's own inset **above** its controls, and that is the page's padding (`PAGE_PAD`,
the same 22 px the page keeps at every edge). Not a decoration: the panel ends at the page's edge, so the
room *below* its last line is already 22 px of page background — with six pixels above the controls and
those twenty-two below them, the buttons read as glued to the line where the content stops. The padding
lives in the shared `foot_panel`, so the home screen, a picker, the ride list and the settings page have it
by construction rather than one `add_space` per page.

### Boxes: a question, or a piece of news

Two things are worth interrupting a rider for, and both are one box in the middle of the window: a
**question** that can be answered wrongly, and a **notice** the rider is owed. The box is an
`egui::Modal` — it dims what is behind it and takes the mouse, so nothing behind it can be clicked by
accident — painted in the app's own form: the navy plate, a hairline instead of a shadow, the same radius
and the same two buttons as every page.

`OK` — the button that answers — sits at the box's left edge and the other one at its right, as far apart as
the box is wide; OK is always in the same place, whichever question it is. `enter` answers with the button that acts, `escape` with the way out (for a notice either key just reads
it), and a click beside the box is the way out as well. Both keys are taken **out of the frame's input** before
the screen behind is drawn: egui's modal layer blocks the mouse but not `input.key_pressed`, and a screen
that read the keyboard behind the box would act on the same `escape` — which would both dismiss the box
and quit the app.

Where they are used: leaving the app is a question rather than a key ("Quit rustbike?", with *Stay* as the
way out); and an import answers with what it did ("3 routes saved", or that there was nothing new).
**Starting a ride is the one action that asks nothing**: the ride begins. What guards it is the screen —
a route has to be picked and the hardware has to be in, so the Start button exists only while both are
true, and a rider who pressed the button the ride is drawn on has decided. (The box that used to ask
"Start now?" described its route and then began it; the description is on the screen already, and a
question whose answer is always yes is a keystroke, not a decision.) Every way to a route — the two
pickers and the ride list — still hands its route back to the **home screen**, which names it and draws its
shape in front of the name, so starting is one place whichever page produced the route. A route that cannot be read is the one case that is not
a ride at all: it is a line in the foot with the reason. And a
ride that is written out says where it went ("Ride saved", with the file), or why it could not be.

A ride that is over asks whether it should be **kept** ("save ride?", with the distance and the time it is
about). *OK* writes the TCX and its sidecar, as the finish line would, and the box then says where they went.
*Discard* writes neither: the journal that was being written as the ride happened stays on disk, and that is
all that is left of it — which is why a ride ended by hand for a test does not end up in the history. That
journal belongs to no listed ride and cannot become one again (the route was never written down), so the app
removes such leftovers at start-up once they are older than `[record] keep_orphan_journals_days` (30 days by
default, `0` keeps them) — one line says how many went. A ride that is running right now is never a candidate:
its journal is seconds old.

A ride deliberately does **not** announce itself: "Ride running" was reported as noise, because whether now
is the time was already answered on the page the route was picked on. And a box that is up during a ride
leaves the ride's own keys alone — only `enter` and `escape` belong to the box — because the rider's hands
are on the bike.

### A HUD over a video

```sh
cargo run -- --overlay route.gpx          # the ride opens as the HUD
```

`t` in the ride view — or the HUD's own **Full view** button — switches between the two. In
the HUD the map and the side column are not drawn and no tiles are fetched; the profile is not
the ride view's panel but a slim strip under the numbers (below). The
ride, its recording and the gears run on. If you resize the HUD by hand, that size is remembered in
`[ui] overlay_width/overlay_height` and the window gets your previous size back on the way out — the app
keeps asking for it for a few frames, because a compositor may drop a single resize request. The panels
have a floor as well, and it is the size the config asks for (`[map] panel_height`, `[ui]
side_panel_width`): a frame laid out while the window is still the HUD's size cannot squeeze them away,
so the profile strip returns at its height instead of as an empty sliver or a token few pixels. Drag a
panel if you want it bigger; smaller than the config it does not go. Seven numbers carry the HUD,
across the middle and in
large type: **speed, watts, cadence, heart rate, time, distance, gear** (the unit is the label, the
number the value — except for the gear, whose unit *is* the thing being watched, so it rides in the
small note under the value; only the speed is emphasised, and each cell is centred on its own middle
— the label above the number, larger and struck twice, because egui ships no bold face). The heart
rate used to sit under them in small type, a third of the size, where it is not read from a bike; it
is a cell of its own now, beside the watts and the cadence. The gradient is deliberately **not** in
the HUD: the number the app
has is the grade it *sent the trainer*, i.e. the route's gradient after the surface's constant offset
(gravel is +1.2 %), so on a flat route in gravel a gradient in the HUD reads as a climb. The full
view's `Grade` cell in the telemetry row keeps it, where there is room to know what it is; the log
prints it too. The gear's metres per crank turn ride along in the gear cell's label. The seven are
sized to sit in one row in the default window (780 px); make it narrower and they wrap, and at the
minimum width they take two rows. The plate
fills the window edge to edge — a plain rectangle, no border and no rounded corners, dark and
translucent enough that the video is still there behind it.

**Under the numbers, the ride's progress**: the same profile the full view draws along the bottom,
slimmed to a few dozen pixels — the route in the same gradient colours, with the white marker where you
are on it. No axes, no legend, no labels: at that height a label would be the only thing left of the
profile, and what a HUD is read for is the shape of what is coming and how far along it you are. It takes
whatever room the window has left, up to 90 px, which is why the HUD's own minimum window is
414 x 210 — 414 px is the narrowest that still lays the seven cells out in two rows, and 210 px is
those two rows plus this strip. A narrower window would need a third row, a shorter one would lose
the strip; either way the rider would be left with the progress line missing and no reason why. A route
whose file has no elevation data draws no strip at all: an empty instrument is worse than none.

**The HUD's window is yours to size** — it is the size you left it in next time. Drag it
smaller and the seven re-arrange: as many side by side as fit, the rest on the row below, so
nothing is ever clipped. A borderless window is resized by the desktop, not by the app: with
KWin's defaults, **Alt + right mouse button drag** resizes it and **Alt + left** moves it. The
plate is also a drag handle for moving, and the hand-over goes out with the **press** — an
interactive move carries the serial of the input event that triggered it, so a request that waited
until the pointer had moved would be dropped. `t` or **Full view** brings the full view back at the
size it had before the HUD took over — and **no box is answered in the HUD**: when one goes up while the mode
is on (the ride finishing asks whether the ride is kept), the window comes back first, and the HUD is not
entered while a box is standing. The size is remembered in `[ui]
overlay_width` / `overlay_height` — 780 x 210 out of the box — which is written back when the
full view returns, the same way a resistance tuned by feel is.

**A mode switch asks for a size *and* a state.** A window at the whole work area — or at the whole screen —
is held there by the desktop and no size request moves it, so the HUD is let out of the **maximized** and the
**fullscreen** state, and the way back asks for both again: `t` costs you neither your window's size nor your
maximized or fullscreen window. Both states are *read* from the window's own report (the compositor's
configure), which is what makes giving them back possible — a fullscreen you made in the desktop was never
asked for by the app and would otherwise be gone after one trip into the HUD. The state is
asked for **on its own**, not tied to the size: a desktop can take the size and keep the state, and a
window like that is the right size, answers no move hand-over and drifts a little with every switch. And a
state request never travels with a size request in the same batch: a client size request is what takes a
window *out* of a state of the desktop's, so asking for both at once means our own size undoes the state we
just asked for — a fullscreen window then needs several `t` presses to come back, and every switch walks it a
little. The state is the request; the size belongs to the switches that are in no such state.
Which is also why the full view **asks to be put back in a fixed corner** (`50, 50`).

Honest about the backend, because this is the one thing the app cannot do under Wayland: it can neither
**set** nor even **read** its own position there — `winit`'s Wayland `set_outer_position` is an empty
function body ("Not possible on Wayland") and a Wayland client has no way to ask where it is. On X11 the
request does what it says. On Wayland a window rule does it — the same rule as above, one row lower:

    System Settings → Window Management → Window Rules → New
      Window title · is · rustbike          (a second rule for rustbike overlay, if you want the HUD fixed too)
      Position        → Force → Yes         50, 50

**Force**, not *Apply initially*: an initial rule is applied once when the window appears, and the desktop's
own placement wins on the next switch — which is exactly the drift. *Force* is re-applied continuously, so
the window stays where you put it. Whatever the desktop holds differently is named in the footer, with the size
and the state it kept.

**And when a window walks on every switch, it is the *size* that does it.** Measured, not guessed: with the
HUD dragged to about the full view's size — so that a switch changes nothing but the state and the frame — the
window does not walk at all, while the frame toggle kept happening. So the app-side fix would have to keep the
window's **size constant**: the HUD drawn as a small plate inside a window of the ride's own size, transparent
around it, with the plate's size and place from the config instead of a dragged window corner — and the mouse
on the plate only where the window is not click-through, because on Wayland one input region covers the whole
window. That is a worse HUD than the one you have, which is why the **window rule** above is the way to hold a
place. Nothing else the app sends moves anything: no move request ever, and once a mode has arrived the app
asks for nothing at all while the ride runs (a test holds that).

A value the ride does not report is *absent* rather than zero: a ride without a chest strap
shows `-` in the heart rate's cell, never `0 bpm`. The seven keep their place either way, with a dash —
a hole in the row would move the numbers the rider is reading.

**Why the HUD is not a second window of its own.** It cannot be, on Wayland:
`winit`'s `set_visible` is an empty function body ("Not possible on Wayland"), so the ride's window cannot be
hidden while a small one floats over something else; `set_minimized` refuses to *un*-minimize ("You can't
unminimize the window on Wayland"), so it cannot be stowed either; `set_outer_position` is empty, so it cannot
be moved aside; and `set_window_level` is an empty body, so it cannot even be told to stay behind. Every one of
those exists on X11 — which is why the shape of this feature is forced on Wayland: **the HUD is the ride's own
window, made small**, and a place of your own on the screen is a window rule, never a request.

Three things about putting it over another window, and only the first is the app's own:

- **Transparent** — the window is created transparency-capable, because on Wayland a
  surface's alpha mode is decided when the surface is made, not later. The HUD paints its
  own dark, translucent plate; bare transparency over a bright video cannot be read.
- **Above other windows is a desktop setting, not a flag.** Under Wayland `winit`'s window
  level call is an empty function body: the app asks for it and nothing happens. In KDE:
  *System Settings → Window Management → Window Rules → New*, window title *is* `rustbike
  overlay`, then *Keep above other windows* → *Force* → *Yes*. (Faster: right-click the HUD
  in the task bar or use *Window-Specific Settings* from the title bar menu.) That is why
  the HUD carries a window title of its own.
- **A fullscreen video hides it.** KWin puts a fullscreen window in a layer *above* the
  "above" layer, so the HUD ends up behind the video. Run the video **borderless/maximized**
  instead of fullscreen — to the eye the same thing, one layer lower. A second monitor needs
  none of this.

`[ui] overlay_passthrough` (or `--overlay-passthrough`, which implies `--overlay`) lets the
mouse through to whatever is underneath. That is **the whole window, not just the
transparent parts**, and once it is on the HUD's own button cannot be clicked any more: `t`
is then the way back, the window needs the keyboard and **the plate is no longer a drag
handle**, so the HUD cannot be moved either. Off by default for exactly that reason, and
deliberately **not** on the settings page — nobody has confirmed it does anything on this
desktop, and it costs both the way back and the drag. Edit the config or pass the flag if you
want to try it. The HUD has no title bar, so dragging it anywhere moves the window.

The mouse: the wheel zooms the map, a drag pans it — and leaves the navigation
view. On the end screen the two buttons export the ride and open the history.
The elevation strip answers to the pointer with a readout that follows it; it
does **not** seek the ride.

`h` (and `--history` on the command line) lists the archived rides, newest first,
as a **table** across the whole width of the drawing area the map would have — a
table that stops halfway across the window is a table the eye has to hunt through.
A row is the picture of the ride, then when it was, where, and what it cost:
distance, duration, average and maximum power, average heart rate, the metres
climbed and the standing. Every column but the name is as wide as the widest value
in it and its numbers are right-aligned, so a column can be read down its length;
the name takes what is left over, and gives way first when the window is narrow
(the picture goes before its width does). The heading row sits outside the
scrolling, so a number never has to be guessed at.

The picture is the same small gradient-over-distance the start screen draws in
front of a route's name: a built-in session's from its definition — the same
numbers, so a session looks the same in both lists — and a ride on a file's from
its own TCX, because a sidecar carries the ride's distance and its climb but not
the shape of it. That file is read back **once ever** and kept, so a directory of
rides costs what it costs the first time.

A **workout** ride has no gradients to draw, so its picture is the prescription
it was ridden to — the same filled shape, blue wash under the amber edge, that
the strip under the ride draws. The marks come out of the ride's **own sidecar**,
written when the ride started: not out of the `.erg` in the routes folder, which
may have been edited or deleted since, and which would then put today's
prescription on yesterday's ride. Rides recorded before the app kept the marks
have the workout flag and no picture — they are still marked as workouts, they
just have no shape to show.

Each ride
is measured against the fastest complete ride on the same route: the best one is
marked, every other complete ride carries its gap (`+0:21`, `-0:07`). The
comparison runs over distance, not clock time, so a pause does not push you back,
and a ride that stopped early gets no gap at all — a shorter ride is not a faster
one. The side panel of the ride view shows the reference's best time with its date
and how you stand against it right now. The list is
read from the sidecars in `rides/` — no second index to keep in sync — so a ride
that is still being written is not in it yet, and a sidecar that cannot be read is
named rather than dropped. The rows are the **same size as the route rows** on the
start screen, and so are the two things the list can say instead of a ride — that
there are none yet, and which one could not be read: they are lines of the same
list, and the screen that picks a route and the screen that remembers one should
not disagree about how big a line is.

While a ride on such a route is running, the map also shows **where the best ride
was at that moment**: a ring in the route's own colour (`[map] route_color`, red by
default), drawn under your own blue arrow. The **elevation profile** carries the same ring at the
same moment — on the strip's own line over distance — so the comparison is legible with the map out of
view, in the compact HUD as well as in the panel. Both come from one figure (`ghost_distance`), so the
two views cannot disagree about where the ride being compared was. It answers
"am I faster than last time?" by position instead of by reading a number — the ring
ahead of you is a ride that is ahead of you. The comparison is over moving time on
both sides (`space` freezes the ring with you), the ring is interpolated inside the
100 m bins so it slides rather than steps, and past the reference's own finish it
waits at the finish instead of vanishing. It needs a **complete** archived ride on
that exact route: until one exists the side panel says so, and there is no ring.

To see it without riding a whole route first, plant a reference ride headless —
`--simulate` writes a normal archived ride in seconds, and the window then compares
against it:

```sh
cargo run -- --simulate --speed 60 route.gpx    # plant a 60 km/h "best" (the planted ride is locked out of Strava)
cargo run -- --no-ble --speed 50 route.gpx      # ride it: the ring walks away ahead
cargo run -- --no-ble --speed 70 route.gpx      # or catch it: the ring sits behind
```

At the end of the route the ride stops itself: a **`FINISHED`** banner names what
happened and the file it went to, and the **end screen** replaces the map with the
ride's numbers (time, distance, climbed, samples, average and maximum power,
average and maximum heart rate) plus a button that **exports** the ride — the TCX
and its sidecar are copied to `<data_dir>/exports` (or `[paths] export_dir`, if
you set one) and stay in the history as well. The log keeps the same lines
(`finish - 5.18 km in 33:46 (+0:14 vs best)`, `ride written: .../ride-<unix>.tcx`,
then the summary). Values the ride never reported are left out rather than shown as zero,
so a ride without a chest strap simply has no heart-rate part.
`space` starts a new ride. Every ride is written to `<data_dir>/rides/`: a
crash-safe journal at 1 Hz while it runs, then the TCX and a sidecar JSON with the
route id and the 100 m distance-bin splits — the two things a TCX has no field
for, and which cannot be re-derived from a file written without them. A window
closed in the middle of a ride writes out what was ridden, so a ride that is
stopped early is kept too.

A ride that was **paused** is not a ride that was ridden slowly. The paused
seconds — standing at the start line, a break in the middle — stay in the journal
(that is what it is for), but they are left out of the summary and out of the
TCX, so neither the end screen nor Strava averages a minute of standing still
into the watts, and the lap's time is the time that was ridden. Counted, those
zeros turned a real 152 W ride into "avg 143 W".

Because the journal is the ride and the other two files are derived from it,
`--recompute` works every archived ride out again from its samples and writes back
what no longer agrees — that is how the rides recorded before the line above was
true were brought up to date. A ride whose files already say what its samples say
is left alone, timestamps included, and a ride whose journal is gone is reported
rather than blanked.

While a ride is running the app asks the desktop to hold its idle timer, so the
screen does not go black in the middle of one (measured on KDE with a 5-minute
blank timeout — recovering it means getting off the bike). The request is taken
when the ride starts and given up when it ends, and can be switched off with
`[ui] keep_awake = false`; the log says whether the desktop granted it.

### What a gear is here: effort, not speed

**The KICKR CORE 2 does not apply the gear ratios this app sends.** Measured on 2026-10-31 from the
recorded rides — metres of ground per crank turn stayed at **7.1 m** while the app's gear went from 10
to 18, in rides with the Click pucks *and* in rides with a handlebar remote. That 7.1 m is the
trainer's own constant, and an earlier reading of the same number as "the gear the app happens to be
in" was circular; it only looked like confirmation because the app was in gear 13 at the time. Wahoo's
own FAQ says virtual shifting "only works with Zwift", and in the Zwift Ride bundle it is the *trainer*
that shifts, told by controllers paired to it — not an app.

What this trainer does obey is the **slope**, which is verified over whole rides (1358 accepted writes
of FTMS opcode `0x11` in one of them). So a gear is sent as resistance:

    sent gradient = route gradient × difficulty + surface + gear

`[shifting] gear_resistance_pct` is what one gear step is worth (default **0.4 %** of gradient, `0`
switches it off), and **the gear the ride starts in is the neutral point** — nothing changes until you
shift, so a ride feels exactly as calibrated until then. Up is harder, as on the bike:

    gear 14/24 (harder)  <- remote
    gear 14/24 is +1.2 % of gradient (0.40 % per gear; gear 11/24 is neutral)

This is what the apps that support shifting on this trainer do as well ("shifts the gears and sets the
trainer's resistance for each one"). The honest consequence: **a gear is not a ratio here, it is a step of
resistance** — the trainer keeps its own ratio, so its *reported* speed never follows a shift, and the log's
metres-per-crank-turn line is a constant of the trainer rather than something a shift moves. What follows the
shift is the **ridden** speed, through the watts: harder gear, same cadence, more power, more speed — the way
a bike works. `d`/`D` still tune the same resistance by hand, for the ride's constant — the two are added.

### Why the log prints metres per crank turn

`speed / cadence` is built from two quantities the trainer *measures*, so it needs no trust in its
power or resistance model (both closed firmware) — which is exactly why it was able to show that the
gear ratios never arrive. It is logged at the start of every ride, against the rider's own bike
(`[shifting] bike_m`, measured the same way from an outdoor file). On a trainer that applies the
ratios it would move with the gear (`ratio × [shifting] wheel_m`); on this one it stays put, and that
is the finding, printed rather than assumed.

### Where the speed comes from

Not from the trainer. Its reported speed is **slope-blind** — metres per crank turn stays at ~7.1 whatever
the gradient — so a ride that shows it shows the same number climbing as on the flat, which is not a
speedometer but a cadence display with a wheel size in it. The speed is computed here instead, from what
the rider actually pushes:

```text
m·dv/dt = P·η/v − m·g·sin α − ½·ρ·CdA·v²
```

integrated per tick, with `m` the rider plus the bike (`[rider]`), `CdA` the drag area (`[rider] cda_m2`,
0.40 hoods / 0.32 drops), `ρ = 1.225` and `η = 0.97` fixed. Up a climb that costs what a climb costs, and
it is the *power* that buys speed, so the gear moves the speed after all — through the watts it makes you
push, not through a ratio the trainer does not apply.

**No rolling resistance of its own.** The surface is already in the gradient the trainer is sent (its Crr
goes out as an equivalent gradient, above), so the watts are being pushed against it; charging it a second
time in the physics made the same ride 2–9 km/h slower than the rider rides it. Measured against his own
recorded Falkenstein ride, the climbs land where they should — 8 % at 7.3 km/h against his 7.2, 12 % at 5.9
against 6.0 on the same GPX — and the flat stretches land where the **surface** puts them: 20.8 km/h against
18.9 outdoors on that route's short flat pieces, and 21.8 km/h at 118 W on a long flat one. The slope-blind
number the trainer would have reported instead is not the app's speed and travels beside every sample as
`trainer_speed_kmh` — on that Falkenstein ride it claimed 27.7 km/h on the flat.

A descent is capped (`[rider] max_descent_kmh`, 55 km/h) because a rider brakes, and the model would
otherwise run to its terminal speed. Without power — `--no-ble --speed 60`, where that flag *is* the
speed, or a ride with only a strap — the reported speed is the only one there is, and it is used; a
`--speed` ride therefore keeps its speed up a climb too, and its power readouts stay empty (nothing
simulates watts). The trainer's own number is not thrown away: it
travels with every recorded sample as `trainer_speed_kmh`, beside the ridden one.

### Shifting at the handlebar

On a **Zwift Click v2 pair**, `+` on the right shell shifts up and **`B` on the
same shell shifts down** — `B` is the one button that always works. The left
puck's paddle shifts down as well, but Zwift only delivers its button events for
about 24 hours after the puck has been "unlocked" by the Zwift app, so it is the
bonus, not the plan. A single tap is one gear: a press is an edge (the release
frame re-arms it), and the pair's relay of the same press is swallowed.

A `Click` (v1), a `Zwift Play` or a `Ride` works as it always did — direction
from the button bit, `+` up, `-` down.

**A cheap Bluetooth media remote works too** — the one-button kind sold for
phones. Your desktop gets it as a *keyboard* and so does this app: it is read
from the kernel (`/proc/bus/input/devices`), matched by a **substring of the
device's name** rather than its address, because this class of device advertises
a random address and its event node moves with every reconnect. `[devices]` names
the device, the two key codes (out of the box: *volume up* shifts up, *volume
down* shifts down) and whether to hold the device **exclusively** — with the grab
on, the desktop stops turning the volume up when you shift. That reader is opened
by **Connect** on the start screen, so the keys belong to the app from that
moment, and *Disconnect* hands them back. Which keys the buttons send is learned
on the settings page; see [Configuration](docs/configuration.md#devices-the-handlebar-remote)
for the udev rule that lets the app read the device without opening every
keyboard of the machine to your user.

**Both at once, and the one thing to know about it.** Pucks and a handlebar remote
are independent paths — the shells arrive over Bluetooth, the remote through the
kernel — and a press from either one is the same gear step, so they can be used
side by side (the remote is the reliable one, the shells are the ones with the
paddle that feels like a shifter). The catch: **once a remote is configured
(`[devices] shifter_name` is not empty), the app stops looking for a missing
shell.** That hunt (three scans, ten seconds apart, only while nobody pedals) is
what catches a Click v2 that is asleep until a paddle is tapped, and it is off
because each of those scans tears the running session down — with a remote in
your hand, the shifter is not missing. To ride on the pucks alone, **empty
`shifter_name`**; to keep both, wake the shells (tap a paddle, or unlock them in
the Zwift app for a day) *before* pressing Connect, and their row in the
connection column will show `Shifter: Zwift Click v2 (right shell)`.

**A Click v2 drops its link on its own if Zwift never unlocked it** — its LED
flashes blue ("ready to pair") for the whole ride, and after a while the link
goes. That is the device, not this app: BikeControl's troubleshooting puts it as
"if you don't [connect it once in the Zwift app] BikeControl will need to
reconnect every minute". So the app treats a dropped shell as routine and brings
it back on its own — the log says which path and how long it took. Measured over
one ride of 35 minutes: seven drops, and 21 to 114 seconds until the shell was
back, because BlueZ answers `In Progress` for a while before it lets the link be
re-established. Connecting the shell in the Zwift app for a few seconds unlocks
it for about a day, after which it stays up — that is the only way to avoid the
reconnect entirely.

The right-hand column carries the shifting hint: an arrow and a green-to-red
colour for how hard the road ahead is, how many gears the change is worth, and
underneath it a magnified window on the real elevation profile — the stretch
behind and ahead of the wheels, coloured by gradient.

Both halves of the comparison are **stretches, not points**, and the picture says
so. "Now" is the gradient averaged over the 75 m just ridden, "ahead" the average
over the 100-300 m in front of the wheels. In the profile window the white line
marks where the wheels are and the **shaded band is exactly those 100-300 m** the
verdict averages over — the same stretch the hint is judging, drawn, so the rider
can see the road the arrow is talking about. Reading the road as an average is
what makes the hint say "this is a climb" rather than "this metre is 3 % steeper
than the last one". The window's height is auto-fitted to the stretch it shows,
which is what keeps the small waves readable. Riding outdoors the rider sees all
of this for free; on the trainer the hint puts it back, so the small waves are
shifted for before they arrive rather than ground out a gear too hard.

## The start screen

Run the window without a route and it opens on the **home screen** — the front end of a session, in the
order a ride is set up in: pick a route, pick the surface, start.

Its mark heads the **connection column on the right** and not a printed name: the wordmark is *in* the
picture, so a label under it would say "rustbike" twice, and the line that used to sit under the name is gone
with it — the sections below say the same thing in the order a ride is set up in. It is the dark-background
artwork out of `assets/` (see the credits below), compiled into the binary and uploaded once per screen — egui
has no SVG renderer, and one picture that never changes is not worth a dependency. The printed title survives
only as the fallback for a picture that will not decode, because a headless home screen is worse than a plain
one. It used to stand over the form; on a small screen that height is worth more to the form than to the
picture, so it moved into the column and the form starts with *Route*.

Bracketed after a name is the key that does the same thing. On screen it is **not** in the label — a label
says what a button *does* — but in that button's **tooltip**, which is one small plate the app draws the
same way everywhere: the page's own navy a step translucent over it, a hairline, a 8 px corner (a step
rounder than a control, because it is not one), a little more air than a button has, and its line read at
one size for every tooltip in the app — 12 pt before your own *Text size*, a step below a list row, because
a tooltip is a fact you read in passing and not a row you read.

```
REAL ROUTE (r)      your own files         →  the picker, then back here with one picked
VIRTUAL ROUTE (v)   built-in sessions      →  the picker, then back here with one picked
HISTORY (h)         rides already done     →  the ride list; a row picked there becomes your route
1/2/3               street | gravel | mtb  what the ride costs
DIFFICULTY          a slider, 0.10 - 3.00 x what the ride costs, scaled - 1.00 rides the route as it is
+/-                 the same value, one step of 0.05 at a time
MAP/LINE/ARCADE/GLIDER  what the ride looks like — mouse; the map needs a route from a file
CONNECT (o)         wakes the hardware     — the right-hand column says what came of it
READY / WAITING     the verdict             — a green tick, or what is still missing
QUIT (esc)  CONFIG (c)                     the way out of the app, and the one page this screen edits its
                                           constants on — the two at the left end of the strip, a step apart
START RIDE (enter)  begins the ride        — drawn only when the hardware is in and a route is
                                           picked; it begins at once, no box; the amber button at the right end
```

The three ways to a route stand **together in the content** — the ride list is one of them, because a
route you have already ridden is a route you can pick up again — and the **foot** carries the page's own
controls (Quit, Config) at its left end and the ride itself at the right, as it does on every other page
of the app.

The **hardware has a column of its own on the right**: one row per device (trainer, strap, shifter), each
with a mark that **stays** — a hollow ring while it waits, a green tick once it is in, a red cross for a
device that went away (the row keeps the name, so a rider sees *which* one) — and `READY - GO!` once the
slope has been accepted. The device's name is part of its row (`Trainer: KICKR CORE 3684`), which is why
there is no separate summary line; the trainer's tick means the ride can **use** it, handshake included,
so there is no row for the slope either. It is the app's *state*
rather than part of the form a ride is set up in, so it stands beside the centred block, from the first
frame, saying *nothing connected yet* until it has something to report. While a connection is being set
up it shows a **spinner**: a rider who has just pressed the button is watching that column, and four
seconds of a still screen look like a button that did not work. If the connection ends by itself — the
trainer goes to sleep, the link goes — the rows go back to waiting, the reason is written under them,
and the screen lets go: no ride can be started on a session that is already over.

**When** the hardware is woken is the rider's decision, not the app's: `o` — or the **Connect** button,
which now stands in the connection column on the right, under the device rows it opens — opens the
connection, and picking a route deliberately does **not**. The trainer may be paired to the Wahoo app and the
remote to a phone; a highlight on a row has no business taking them away. Above it stands the verdict
(*ready*, with its tick, when the hardware is in), and
**Start ride exists as a button only once the hardware is in** — a ride that cannot happen is not
offered. The Connect button reads *Disconnect* while a session is up, and gives both devices back. A
route handed in on the command line (`rustbike route.gpx`) connects on its way into the ride, because
there is no screen to press it on.

The **surface** and **view** rows are **buttons** — the same control the settings page's switches are
(`Button::new(..).selected(..)`, framed in both states, the chosen one on the amber) — and each carries a
**pictogram** in front of its name: a road, a grain scatter and a mountain profile for the three surfaces,
a pin, a ruler, a circuit and a canopy for the four views. Between the two there is a **light padding**
(a little more than the gap egui gives a checkbox and its label), so a mark reads as a mark and not as
half a word.

The marks are **glyphs** — `egui_material_icons` brings Material Symbols as a font egui lays out as an atom
beside the label — and that replaced seven hand-painted shapes on 2026-11-07. Why: a drawn set standing
next to a designed one is two styles on one row, and the row that mixed them was already there. The honest
cost is the face: **~1.5 MB in the binary** for the marks the app uses, and the set has no glyph for
stones, a glider or an arcade floor, so those three are the *nearest* glyph rather than a drawing of the
thing. What the font buys is the rest of the app: every button now carries a mark from the same set, which
a small drawing module could never have offered.

(The hand-painted route marker and the glider's triangle are still shapes — they are **marks of the data**,
not pictures of a button.)

Two decisions belong before a ride rather than inside it — **which route**, and **what you are riding it
on** — and this is where both are made. Nothing is ridden off this screen by being *highlighted*: a route
becomes the ride by being picked on its own page and named here, which is why the amber button waits.

**A picker is a page of its own**, in the place of the home screen:

* **Real route** (`r`) — your own files: every `.gpx`/`.tcx` in `<data_dir>/routes`, in a table that says
  what tells two routes apart — the distance, the ascent, how many climbs, and, for a file that carries
  the clock of the ride it was recorded on, the day and the duration. A file that cannot be read is listed
  *with the reason* instead of silently going missing, and picking it says why rather than opening a ride
  over it. The picker opens on the first route that can actually be ridden.
* **Virtual route** (`v`) — the sessions that come with the app: no track of your own, no place, just a shape.
* **Workout** (`w`) — the `.erg` files in the same folder: a **load prescribed over time** instead of a shape. A
  list of its own, with its own two numbers (how long it runs, the load it averages) and the bin, because a
  rider looking for a prescription is not looking for a road. Its picture is the prescription itself — the same
  blue wash under the same amber edge that the strip under the ride draws, so a step is a step in the list, on
  the page and on the ride.

All three are **tables**, drawn by the same code as the ride list: a picture of the route, the name in the one
column that gives way, and the numbers right-aligned beside it under a heading row. A date and a duration
only appear where the files have them — a route drawn by hand carries no timestamps, and a column of
dashes would only take room from the name.

`up`/`down` (or `j`/`k`) read the list, `enter` — or a double click, or the *Choose* button — takes the
row the cursor is on and goes **back to the home screen** with it, and `esc` (or the *Back* button) goes
back without taking anything. The home screen then names what was picked, and that is what *Start ride*
rides. Both lists are long, so they scroll; the controls and the small print stay in the window's bottom
strip.

**History** (`h`) opens the same ride list the ride view shows (the table described above)
in the place of the home screen — and there it is a third way to a route: a row that is
picked (`enter`, a double click, or the *Choose* button) **hands that route over** to the
home screen, which names it and leaves the ride to be started there. That action and the
*Back* button sit at the foot of the page, which keeps its strip of the window whatever the
list does — a hundred rides scroll, the two buttons never leave — and `Back`, `h` and `esc`
all go back to the home screen, which is where every ride starts. A ride on a built-in
session comes back as that session; a ride on a file comes back as **the ride's own TCX**,
which is the route that was ridden, exactly, and sits right next to the sidecar — so a route
file the rider has since moved or deleted is no reason for the list to be useless. The one
exception is a ride that was a **workout**: the recorded track of a workout is not a road, so
that row comes back as the workout it was ridden to — the prescription out of the ride's own
files, which is also the picture the home screen then shows. A workout recorded before the app
kept the prescription has no such file to come back as; that row falls back to its track, and
the foot says so. The
surface and difficulty it is ridden with are the ones the home screen is showing, as for any
other route picked there. Inside a ride (`h` in the keys above) the list is read and not
picked: `enter` there would mean ending the ride in progress.

**Every row ends in three squares** — an **upload**, a **picture** and a **delete** (with `[strava] enabled = false`
the upload gives way to the **manual** hand-off, the two being alternatives), one
in each of the columns the table reserves for them (headings `upload`, `picture` and `delete`, or `manual`
in place of `upload`, and all the same size). Each is a single
pictogram: an earlier version carried the word beside it, and the button came out heavier than the row it
belongs to; the word lives in the heading above and in the **tooltip**, which says what happens rather than
which key does it. **None has a keyboard shortcut.** They are painted into the row rather than laid out
as widgets (`src/ui/table.rs`, `RowControls`), because the row is already one allocated rect with a click
sense and a widget inside it would advance the layout a second time — and the room they need is reserved in
the row's own layout, so a row that changes state does not move the columns beside it.

**A ride can also be deleted from it**, with the row's own delete square (the marker walks with
`up`/`down` as anywhere in a list, and the mouse works too). It is **asked before it is done**: the box
names the ride (`2026-10-24 10:49 · Falkenstein - 14.7 km` — the row's own words) and says what goes, and
*Keep* or `escape` leaves every file where it is. Answering *Delete* removes **the whole ride**: its TCX, its
record (`…meta.json`) and the journal it was written through (`…jsonl`). One ride is three files, and the
sidecars *are* the index this list is built from — so afterwards the list is read again rather than one row
dropped, which is also why the deleted row cannot come back on the next look. The ride list of the **ride
view** carries neither square: there `d` is the resistance, `enter` would end the ride, and the archive is
not the ride's to change.

**A ride can be uploaded to Strava from it too** — the **upload** square at the end of its row. It asks
before it acts, like the delete beside it, and the box names the ride and says what the activity will be
called. It goes up as a **VirtualRide** — the type a trainer session has on Strava — with the surface
(gravel, MTB) in the name, since Strava's type is one value and not a set. A ride the **app drove** rather
than a rider riding it (`--simulate`, or a window without hardware) wears a **lock** where the cloud would
be instead: it never goes up, because nothing on it was ridden — the speed is a flag, the power a constant.
The lock stands on both ways to Strava, the cloud and the file, and its tooltip says why.
A ride Strava already has wears the **tick**, greyed out, where its upload button was — the whole
point of the feature is that a ride is not handed over twice — and a ride on its way is greyed as well.
The **picture** square between them draws the ride's card and shows it in the file manager, selected — ready
to be dragged onto the activity on Strava, which is the only way a picture gets there (the API takes no
media): see [A ride's card](docs/card.md).

**The manual square** is the way up for a rider with **no API application at all**: it shows the
ride's own TCX — the file the API would have sent — in the file manager, selected, and opens Strava's own
file uploader, so the two meet in the browser and nothing is sent by the app (`src/strava.rs`, `UPLOAD_PAGE`).
It asks nothing either, and it is the fallback: it is shown when `[strava] enabled` is **off**, because that
switch offers the API upload and the two are alternatives rather than two buttons at once. What
it cannot do is report back: no request is made, so no answer says the ride arrived, and the row wears no
tick. It does write one note into the ride's own sidecar — *that the app showed the file and opened the
page*, never that the ride arrived — so the manual square greys out afterwards while the API square stays
pressable. **Nor is the API upload afterwards an answer** (measured 2026-11-08): it was answered with an
activity id and no `duplicate`, so whether Strava made a second copy is invisible from here — the upload's
question therefore names the hand-over and its date first. Hand a ride over *or* upload it, not both.
Together with the picture it makes the manual way one of the squares that needs no Strava at all.

The row's squares are the app's only per-row controls, which is why they are painted into the row instead of
being laid out as widgets, and why they stand in columns of their own: see the paragraph above.

The permission is asked for once and is **`activity:write` alone** (`src/strava.rs`, `SCOPE`): the app never
reads anything back from Strava, so it asks for nothing that would let it. The consequence shapes the code —
"is this ride already up there?" can only be answered by the upload itself (Strava calls it `duplicate`, and
the app then *adds* the activity id it names), and by a marker in the ride's own sidecar
(`RideMeta::strava`), which is written **only** once Strava has confirmed the file became an activity:
`POST /api/v3/uploads` merely queues it, and `GET /uploads/{id}` is what says so
(`an_upload_walks_from_queued_to_an_activity`). A hand-over writes a field of its own
(`RideMeta::handed_over`) and makes no claim about Strava — it records only that the app showed the file and
opened the page. A failed or interrupted upload therefore leaves the ride exactly as it was and can be
repeated — the file is never the thing that is at risk.

The work runs in a thread of its own with a channel, like the fan and the MQTT publisher, and it lives in
the **root** of the app rather than in the list that asked: a rider presses the button, closes the list,
starts a ride, and the ride still has to be marked when Strava answers. The flow is a plain function over
a `say` sink (`strava::run`), which is what makes it testable without an account: the callback parser, the
token exchange and its rotation, the multipart body byte for byte, and the processing state machine are all
driven against a `TcpListener` of the test's own (`src/strava.rs`, `mod tests`). What is **not** covered by a
test is the real upload: that needs a Strava account, and it is the one step a rider has to watch — the app
says what it is doing in the foot, and what Strava answered.

**A finished ride can be given a picture of itself** (`src/card.rs`, `--card <ride>`): the mark, six numbers
and the route's own profile, drawn as a PNG and written beside the ride's export — after an upload that Strava
accepted, and any time on the command line, which is also how it is looked over before anything is uploaded.
It exists because **Strava's API cannot take a picture**: `POST /uploads` carries the activity file and nothing
else, and media is behind the partner API, so the app draws the card and the rider hangs it on the activity by
hand. Drawn with the face and the colour ramp the app already carries (the strip's own `gradient_color`, the
same 180 columns of ridden distance), and drawn **here** rather than in a screen, so the picture is testable
without a window — a test renders a card and holds its pixels. See [A ride's card](docs/card.md).

For a rider rather than for whoever reads the code, the manual has a [Strava page](docs/strava.md): the
one-time setup step by step, the first upload, the tips, and what the app deliberately cannot do.

The token is a file and not a config key: `<data_dir>/strava-token.json`, written `0600` at creation
(`the_token_file_belongs_to_its_owner`), renewed while an hour is still left on the access token, and the
rotated refresh token written down at once — Strava invalidates the old one with every renewal. Deleting
that file is how you disconnect.

The settings page has a **Strava group**, and it is almost entirely a report: the one thing it decides is
the `Upload` switch, while `Application` names the app it is registered as and `Connection`
says how the connection stands — three states, from *no API application yet* to a bare *connected*
(`crate::strava::Connection`). The line says the **state** and nothing to count: how long the token has left
is the app's business, and a rider does nothing with the hour. The client id, the secret and the token are deliberately **not** on the page:
the first two are hand-written into the config, and a credential that reaches a screen has been shown.
`the_connection_line_never_carries_the_token` pins that the line is built from the state and from nothing
else, and `the_strava_group_reports_the_application_and_the_connection` draws the page and looks for every
one of those lines — including the secret's absence.

The picker of the real routes is the **library**: the files themselves, nothing else — no index, no
database, so a file dropped into the folder is there on the next look. **Importing** lives on the
settings page, in the *Routes* group (the *Import routes* button, or `i`), because it is something done to
the library once rather than a step of every ride: it asks the **desktop's own file dialog** for a folder
and copies every route file in it that the library does not have yet — never overwriting what is there,
because the rider's own copy wins, and never walking into subdirectories (the folder is a shelf, not a tree).
There is nothing to configure for it: no import directory in the config, because the folder is what the
dialog is for, and the portal remembers the last one for the next time. The number of routes the library
holds is written beside that button.

### Training profiles

Above your own files the list carries the **sessions that come with the app** — a list of stretches instead
of a track, so no place and no GPX:

    Flat 20 km            20 km at 1 % - one gradient, no shifting
    Rolling 40 km         10 x (3 km at 0.5 % + 1 km at 2.5 %)
    One Climb 15 km       10 km at 1 %, 1.5 km at 3 %, 3.5 km at 1 %
    Climb 10 km           1 km at 1 %, 8 km at 5 %, 1 km at 1 %
    Intervals 3 x 2 km    5 km at 1 %, then 3 x (2 km at 5 % / 2 km at 1 %), 4 km at 1 % out
    Two Climbs 20 km      5 km at 1 %, 3 km at 4 %, 4 km at 1 %, 4 km at 3 %, 4 km at 1 %
    Two Climbs 10 km      3 km at 1 %, 1 km at 5 %, 2 km at 1 %, 2 km at 6 %, 2 km at 1 %
    Ramp 10 km            3 km level, 3 km at 10 %, 4 km level

They run easiest first, and `Ramp 10 km` is the steepest thing on the list: level to the 3 km mark,
then 10 % for three kilometres — 300 m of climbing in one piece — and level to the finish.

**They are files, like your own routes** — one `.toml` each in `<data_dir>/virtual-routes/`, a sibling of
`routes/`, and that folder *is* the list: nothing about a session is defined in code. Drop a file in and it
is a route the next time the list is opened (no restart); delete one and it is gone; a file that cannot be
read is a **row that says why**. One file is a name, an optional note and its stretches in kilometres and
percent — `stretches = [{ km = 3.0, pct = 1.0 }, { km = 8.0, pct = 1.0 }]` — and the file name names the
route when the file does not name itself. The eight above carry a number in front (`01-flat-20-km.toml` …)
because the list runs easiest first and a directory has no order of its own. They are written into the
folder **on the first start only**, so deleting one stays deleted; **six workouts come with them** in the same
folder (`09-easy-spin-20-min.erg` … `14-vo2-max-5-x-3.erg`, an easy spin and then sweet spot, tempo, threshold,
over-unders and VO2 — all in percent of your FTP, so they adapt to your own threshold instead of carrying
somebody else's watts). **Designing one is a page**: `n` in the
virtual-route picker (or *New route* in its foot) opens the editor — name, note, stretches, and the shape drawn
under them, which can be dragged: a stretch up and down for its gradient, a boundary sideways for where it ends,
`ctrl+z` to take a change back — and the two squares at the right end of a row open that file for changing
(`e`) or delete it after asking (`d`; the file *is* the route). It writes the same `.toml` a hand would, into that folder; the settings put the
files that come with the app back if one is missed (*Restore the shipped files* — nothing that is still there is
overwritten, because a file you edited is yours). The picker draws the selected route's shape page-wide above its foot, so a choice is made by
looking at the shape and not only at the numbers. A route in that folder is a route like any other: best time,
ghost, history, because its identity is the shape it has. See [Routes](docs/routes.md#the-virtual-routes-folder) and
[the editor](docs/views/editor-page.md).

They are the rides for **not shifting**: the gradient is chosen rather than found, so the gear
stays where it is and the effort is the thing you set. That is also what makes them the thing to
ride in the compact HUD, where there is no map to watch — the profile panel and the five numbers
are the whole ride.

**The same folder takes a workout, too — and six of them come with the app.** An **`.erg`** file — what a
training platform exports when the
workout is written in watts rather than in gradient, or in percent of your FTP (the `.mrc` flavour), which is
read with `[rider] ftp_w` when the file does not carry a threshold of its own — is dropped into
`<data_dir>/virtual-routes/` and appears in a **list of its own** (`w`, or the *Workout* button beside the
other two), with its length and its average load under the headings *time* and *load* — and the bin, since a
`.erg` is a file of the rider's own. The app's own six (`09-easy-spin-20-min.erg` … `14-vo2-max-5-x-3.erg`) are
written into that folder on the first start beside the routes, all in **percent of your FTP**: an easy spin,
then sweet spot, tempo, threshold, over-unders and VO2 — each one a session rather than a single number.
Riding one is not riding a road: the trainer is sent
a **power target instead of a slope**, so there is nothing to shift and no gradient to read, the ride ends on
the workout's own clock, and the strip along the bottom is the **prescription** — a blue wash with its own top
edge in the app's amber, so the white line of what you actually held reads on it. In the telemetry row the
gradient cell becomes the **target**, the side column says what the
session asks for now, how much of it is left and what it changes to next, and the graph view draws the
prescription as a dashed line over your own watts — and the graph is the **only** view a workout has: a load over
time has no place behind it and no road under it, so the other four chips are disabled with that as their reason,
and the surface and difficulty rows are switched off with theirs (its trainer is asked for a power, not a slope).
See
[Routes → Workouts](docs/routes.md#workouts-erg-files).

The rows carry a name, the distance, the metres climbed and what the session is —
and in front of the name a small picture of the session: `[graph | name …]`. That picture is the same
gradient on the same fixed axis and in the same colours as the strip above, one column per pixel, so a
row can be told apart without being read: level stretches are the flat line, the steeper the climb the
taller the columns (the ramp fills its picture, `Flat 20 km` is a thin band at 1 %). It is painted by
hand rather than handed to `selectable_label` so that it sits *inside* the row — the highlight covers
the graph and the name together, because a row is one thing. The route rows are also the smallest text
on the screen: they are lines in a list, and that list is long. `enter` rides one, exactly like a file.

A profile **is** a route as far as the rest of the app is concerned: it has a name (which is what
the history and the TCX file call the ride), a distance, a gradient at every point and climbs to
announce. What it has is no location: the track is a straight line east of a point in the fields
north of Munich, so a map of it would be a picture of nothing.

The strip at the bottom follows the same split: a route that came from a file is a place, so the strip
draws its elevation scaled to that route's own lowest and highest point; a generated profile is a list of
stretches, so the question the strip answers is "what is being asked of me" and it draws the **gradient**
on a **fixed** axis (−2 % … +10 %), with the flat line marked. `Flat 20 km` therefore runs level along its
own line at 1 % — the elevation view, stretched over the route's own 0…200 m, drew that same 1 % as a
mountain — and the same gradient is the same height in every session, so two profiles can be compared at
a glance (5 % stands five times as far above the flat line as 1 %).

A profile ride therefore **shows no map**. The ride view draws the session as a line instead —
the kilometres as ticks with their captions under the line — a gap below it and set big enough to be
read off the bike — the finish as a heavier tick, and on a row of its own below the captions the two
numbers a rider reads at a glance: `x km / y km` beginning where the line begins, and what is left to
ride ending where the line ends, with no words. Nothing is written on or above the line: that space
belongs to the marker, and where you are is an arrow **over** the line with its tip
pointing down at it, so the line and its kilometre numbers stay the readable part and the one thing
poking out over the top is you. Once a reference ride exists on that profile, a ring in
the route's own colour where *it* was at this moment, hanging over the line the way the arrow does:
the same ghost a route ride gets as a ring on the map. Two rides on the same profile are two rides on the same route (the id comes from the
elevation profile), so a built-in session has a best time and a ghost from its first ride on. The
elevation profile — the shape of the session — is the real part, and it stays where it was, under
the map's place.

A ride on a **real route** keeps the numbers but not the straight line: choosing *Distance* there draws the
route's own shape, filling the view — the same picture the arcade keeps in its corner, north-up, the part
behind the rider in the rider's blue and the part ahead in the line's grey, with the reference ride's ring
where it was at this moment. A bar through a route that is not straight says the wrong thing about it; the
shape says where the ride is going. The two numbers keep a row of their own underneath, because "how much is
left" is what that view is for.

### Settings: the constants, without an editor

`c` — or the **Config** button — opens a second page: the rider (weight, bike, birth date, maximum
heart rate), what the ride costs (the three rolling resistances and the difficulty), the display
(units, text size, the compact HUD's size), the gearing the trainer is told
about (start gear, its implied wheel, your bike's metres per crank turn) and the **library** — how many
routes it holds, beside the *Import routes* button (key `i`, in its tooltip), which opens the desktop's
file dialog to pick the folder to copy from. Pulling new files into the library is done once rather than
before every ride, which is why it is here and not on the home screen.

It edits a **draft** and writes **only what you changed**, in place — the same writer the
feel-tuned resistance uses — so the file keeps its comments, a page nobody touched writes nothing at
all, and **Esc** leaves with the changes unsaved (the home screen then runs with what the file really
says). *Save* — the amber button in the page's foot, `s` in its tooltip — writes them, and answers with
a **box** over the page: the file that was written, and which keys went into it, read away with **OK**.
The file's path used to stand under those buttons as small print; that line is gone, and the box is
where a rider sees the path the one time he asks for it.

**Bluetooth devices** is the one group there that is not a form: *scan* starts a bounded scan and lists
what the radio sees — name, address, signal strength. Under each device stand the purposes it can
actually serve, read from what it advertises (*trainer* for FTMS, *strap* for the Heart Rate service,
*pucks* for Zwift's controller record); pressing one assigns that device to it, and the assignment is
saved as the device's **address**, so the app reaches it without searching for it by name. A device that
serves nothing the app has — a headset, a phone, or the handlebar remote, whose dual-mode chip
advertises without offering a single GATT service — says so instead of offering a purpose that could
never work. Nothing here scans by itself, and a device that is switched off keeps its row (*not in
range*): "is the trainer still assigned?" is the question this page gets opened to answer.

Every page runs under the **Bootstrap-shaped style** (`src/ui/style.rs`) — the home screen and the pickers
included, so a slider, a field and a scroll bar look the same wherever they stand. This page is where it is
being tried out: 6 px corner
radius, a 1 px edge, flat controls that do not grow on hover, a 0.15 s colour transition, and
Bootstrap's filled/outlined pair on the two buttons — amber for the one that acts, outlined for the
way out. A **filled** button is one surface: its edge is drawn in its own fill colour, so nothing is traced
around it, and the same goes for the small square a row of a list carries — the outlined button is the one
that *is* an edge, which is what makes it the way out. A button that carries a **mark** keeps 5 px more air on
its right than on its left: the plate ends a little after the words, so the label does not look pressed against
the edge. A **row of a list** under the pointer (or the picked one) is one surface as well: its plate's edge is its own
fill, not the lighter hairline a hovered control wears. The hover itself is a whisper — a step lighter than the
resting plate, not a highlight — and the **picked** row is the amber plate with dark writing on it, in every
list: the table sets that colour itself, because a picker applies no style and would otherwise show egui's own
blue. A **chip** (the surface and view rows of the home screen)
keeps 5 px on *both* sides, because it is one
word with a mark and nothing else to hold it apart — and the chosen one is the amber plate with dark writing on
it, which the chip sets itself: the home screen applies no style, and a chip that took its colour from the page
was amber on one screen and egui's blue on the next. Two of Bootstrap's own rules are worth naming because the page looked wrong without them: a
**choice** (`no`/`yes`, `off`/`on`, the units, a device's purpose) is a control in *both* states — the
unchosen half keeps the resting plate and its hairline, not bare words beside a chosen sibling that wears
the amber, and its label is the style's own button tier rather than a control's, because it stands beside
the page's fields and not beside its action button — and the **box of a checkbox** is drawn from the root size rather than egui's fixed 14 px, so a
rider who reads the page at 1.5 × gets a tick that grew with the writing and a cell — a control tall —
whose difference from the box is the padding that gets clicked. The colours are the project's own palette, not Bootstrap's blue, and the hover goes *lighter*
instead of darker, which is the one deliberate deviation: a darker dark is invisible on these
surfaces. Text and controls are read at Bootstrap's root size (1 rem = 16 px) rather than egui's
13 px, and the control padding and height follow from it, the way Bootstrap's `rem` scale does.

**Every page of this window** — the home screen, a picker, the settings page and the ride list — keeps the
same **window padding** (`ui::style::PAGE_PAD`, 22 px) and the same three text tiers
(`ui::style::style`: `TITLE_PT` for a page's heading, `CONTROL_PT` for a button, `BODY_PT` for a page's own
prose, `ROW_PT` for a line in a list, `FOOTNOTE_PT` for the small print), so moving between them feels like
turning pages of one app. Its controls and its small print sit in the **same bottom strip** on every page —
the page's action beside its `Back (esc)` button (`ui::style::back_button`), through one helper that also
asks for the frame that settles the strip (`ui::style::foot_panel`) — and the page above scrolls rather than
pushing them off the window. Padding inlays only what is *laid out*: the opaque background a screen paints
stays full bleed, which is why the home screen still covers its window.

Each row's **help** text sits on the field's own line, not under it, and the note of the file a save
writes is in the page's **bottom-left corner** in small print (`FOOTNOTE_PT`, the smallest line on the
page) — it is the state of the file rather than part of the form, so it stays out of the way at the top.

The **form is a menu of groups and the one that is picked**: the ten groups of the page stand as items in a
column on the left (in the app's own *chosen* look, amber for the one on show, with air between them), and the
form beside them holds only that group's rows. A click picks one, `↑`/`↓` walk them (while no field has the
keyboard). The page used to be all ten under each other — a page you scroll through to find the one thing you
came for, with the scroll bar (which runs along the window's own right edge) between you and the form.

What the menu leaves is the form, in **one column** however wide the window is: the menu is what the extra width
is for, and the options are not laid out twice beside each other ("Menü | Config", not "Menü | Config Config").
Its width is the rule it always had: a fixed label column with the labels right-aligned against it, the control
after the gap, and the control column gives way before the window does (up to `FORM_CONTROL_W`) — so nothing runs
at a scroll bar, and a hint that is longer than its column wraps instead. The group's name is the heading **over
the options** — the labels read down a column of their own, so a heading at the page's left edge would belong to
nothing — and the form scrolls on its own when a group is taller than the window. It is `src/ui/settings.rs`'s own rows rather than an
`egui::Grid`, because a grid sizes itself to its widest cell and a block of aligned columns cannot be built out
of an unknown width.

The **whole style** described above is a `ui.scope`: the fields, the sliders and the two buttons of *this*
page carry it, and the rest of the app keeps egui's own look around them. **Buttons are the exception** —
they carry the shape on every screen (`ui::style::button` applies it inside its own call), because a
button that looks different depending on the screen it sits on is the one thing a style is for. The
three-step scale is the same everywhere: the button that *acts* is the amber primary (home screen: *Start
ride*; end screen: *Export ride*; a picker: *Choose*), the one that does something to the library is the filled
neutral (*Import routes*, the two ways into a picker), and the way to another screen — including every
`Back` — is the outline (*Config*, *History*, *Quit*). A button that may not be pressed keeps egui's
faded look — `opacity: .65` in Bootstrap is the same idea. The compact HUD's own **Full view** button is
left alone on purpose: a control of Bootstrap's height does not fit the HUD's own plate, where every pixel
of height is a number or a strip of profile.

### What the surface is for

The surface is not decoration, it is **what the ride costs**. A route file says
`<type>gravel_biking</type>`, but the file is not always right; the ride's own rolling
resistance is the rider's call, and `[surface]` in the config holds one crr per surface —
`0.005` asphalt, `0.012` gravel, `0.020` knobbly off-road.

That resistance reaches the trainer as a **constant extra gradient** (`crr = 0.012` →
`+1.2 %`), not by scaling the route's climbs: rolling resistance is a force,
`crr · m · g`, which is the same on the flat and on a descent — and on a nearly flat
route a difficulty multiplier does nothing at all (`×1.3` of a 0.1 % gradient is still
flat), while this is what makes the speed realistic. `[surface] mode = "crr"` sends it in
FTMS's own Crr field instead, as the specification says; the gradient is the channel this
app has *seen* the trainer obey, which is why it is the default. Both at once would count
the same resistance twice, so it is one or the other.

**That constant is what decides a flat route, and a climb hides it.** Against 8 % of real gradient, 2 % of
surface is a tenth of the load and goes unnoticed; on a route without climbs it *is* the ride. Measured on a
flat 17.8 km test route at 118 W of the rider's own power: `gravel` at **0.020** gives 18.0 km/h, the
**0.012** default gives 21.8, and asphalt's 0.005 gives 25.5 — against the 22.9 km/h the same rider rode it
outdoors. So **calibrate the surface on your flattest route, not on your hardest one**: a value that feels
right in the mountains can leave a flat ride kilometres per hour slow. `0.005`/`0.012`/`0.020` are what a
fresh file is written with, so a value that has drifted off can simply be taken out of the line.

### Setting it by feel

The number is tuned from the saddle, not from a spreadsheet. While riding, `d` takes 0.1 %
of constant resistance off and `D` puts 0.1 % on; the change reaches the trainer within a
second (the grade ramps to it), and the ride says so in the log. **When the ride ends, what
felt right is written back into the config** — as that surface's crr, in place, with the
file's comments and everything else left alone — so it is set once and not once per ride.
Saving happens only if you actually changed something: a ride that felt right as configured
leaves the file untouched. The start screen saves the same way: a difficulty or surface you
pick there and ride with is remembered.

That is the honest way round for this trainer: the KICKR's own model (its stored rider
weight, its gear ratios, whether it honours the Crr field at all) is closed firmware, so the
one thing that can be trusted is the rider saying "this feels like my ride". For reference,
this ride's own numbers: the test route (17.8 km, +75 m) was ridden outdoors at
**22.8 km/h** and in the app at **31.6 km/h** — with the app's old fixed coefficients that
is ~163 W against ~71 W at the same speed, so the old simulation was charging about half of
what the road does, which lands the resistance near +1.8–2.0 % for a rider of ~160 W. Start
somewhere in there, press `D` (or `d`) until the speed you see is the speed you ride, and
the app keeps it.

## The arcade view

`a` in a ride puts a floor of neon lines where the map is: a sunset on the horizon, a road running out of
it, and lines across the ground that come at the rider. It is painted, not textured, and it has no
animation of its own — **the distance ridden moves the floor**, so it rushes when the rider pushes and
freezes when the pedals stop. That is the whole difference between a picture of speed and a speedometer:

```
                       sun on the horizon
    ________________________|________________________   <- horizon
                            /\
                           /  \
        _ / 5 \ _         /    \        <- a sign every 5 km, growing as it comes
                         /      \
   _____________________/________\_____________________
   ^ floor lines every 2.5 m: the nearer, the thicker and brighter
```

- **The road follows the route.** Its course ahead is measured off the track the rider picked, four metres at
  a time, so a bend in the route is a bend in the picture — the road, its edges, the grid's lanes, the signs
  and the roadside shapes all bend together, and a route that runs straight ahead gives the plain wedge it
  always did. "Straight ahead" is the direction the rider is travelling (measured over the navigation view's
  own window), so the picture is the turn rather than a picture of a compass. The floor *lines* stay level
  across the picture however the road bends: they are the floor, and the rush of them is what reads as speed.
- **And the sun travels** — the *other* way from the road, because a camera that turns right swings the world
  left: a right-hand bend puts the bend to the right and the sun to the left. It stands at the azimuth the ride
  began on (straight ahead at the start), and the arc it crosses is a wide one — 300° from edge to edge, so a
  30° bend moves it a tenth of the picture and it drifts instead of sweeping. Off the screen takes the better
  part of a half-circle, and once the rider has come round far enough it re-enters **from the other side** (the
  turn is measured the short way round, so it never slides back across the middle).
- **A corner map** sits top left: the whole route, north-up, with a dot where the rider is, the ridden part of
  the line in the sign's amber and the rest dim (they meet under the dot) — the shape of the ride and how far
  along it the rider is. The plate keeps the route's own proportions, and a built-in session (whose generated
  line has no place behind it) gets none — the same rule that disables its *Map* chip.
- **Every five kilometres** a sign stands on the road with that kilometre on it, in the shape the request
  drew: `_ / 5 \ _`. It appears small at the horizon, grows, and flies out under the rider's feet — the
  number on it is the mark being reached, not the distance ridden. The bottom of the screen says how far
  the next one is.
- **The sun also rises and falls with the gradient**: a climb moves it down until the horizon cuts it to a
  sliver, a descent lifts the whole disc clear of the line. It moves on the same eased value the horizon moves
  with, so the sky and the road cannot disagree.
- **The corners** carry what a cabinet would: the distance and the gradient bottom left, the speed bottom
  right, the countdown to the next sign in the middle. Scanlines over the whole picture, and `PAUSED`
  across the sky when the ride is paused.
- **The horizon walks with the gradient** — up the screen on a climb (more road, less sky), down on a
  descent, at most a tenth of the picture and eased over a few seconds rather than snapping with the route.
- **Shapes at the roadside**: neon wireframes (triangle, diamond, circle, cross) drive past beside the road,
  laid out on slots bolted to the distance and chosen by a hash of the slot — so the same stretch holds the
  same shapes every ride, and they move because the rider does. **A triangle is a gate**: both sides of the
  road at the same distance, the left one mirrored, so the rider rides between the two halves.
- **The sign is a gantry** — twelve metres wide — because a three-metre plaque is a dot nine hundred
  metres out, and a mark nobody sees coming is not a mark anybody meets. For the first two hundred metres
  after a mark its number is also announced across the sky.
- It fits **both** kinds of ride — a training profile and a file — because a distance is all it needs, and
  nothing about the ride changes in it: same route, same grade on the trainer, same recording.
- **Where it is chosen**: on the home screen (*View*: Map, Distance, Arcade, Glider, Graph) before the ride, `v` in the
  ride to cycle, `a` for this one directly. The choice is kept in `[ui] view`; the map is only offered
  where the route is a place, so a built-in session rides on *Distance*.

## The glider view

A Flappy-Bird view, with the one change that makes it work on a bike: **the wing is the rider's power**, not a
tap on a key. Flappy Bird is played with discrete taps and a trainer has none — it has continuous watts — so the
glider does not flap. It climbs while the rider is over the target and sinks while he is under it:

```
height'  =  k * (watts / target(gradient) - 1)
```

Exactly on the target holds the height, so holding the glider in the middle of the screen *is* holding the
effort — a second needle on the same dial the trainer is already turning. The target is 130 W on the flat and
moves 20 W per percent of gradient, so a climb asks for more, exactly as the trainer does; without a power
meter the cadence flies the glider (~2.2 W per turn) and the corner says so.

Every **250 m** a gate leaves an opening that wanders up and down the picture, decided by a hash of the gate's
own number: the same ride meets the same gates — the first one 1 250 m out, so a ride opens on an **empty**
picture and the gates arrive from the right rim instead of hanging in the middle of it on the first frame. Which
gates a frame draws follows from the picture's own rims — the road it covers — rather than from a count of gates,
which is a distance and was too small once the window was wide. The road before the first gate shows a few pale
**speed lines** that scroll past at the ride's own speed (longer and brighter the faster the ride), so a rider
who has just started can see that the world is moving. They end with that stretch — the last one stands short of
the first gate — so they run out of the picture one after another rather than vanishing when the gate appears, and
they are a **corridor into that gate**: a band centred on its opening, wide where the stretch begins and narrowing
to exactly the opening's height by the time the gate is reached, with the lines scattered inside it — something to
aim *between*, and paler than the gates they lead to. A gate met cleanly
counts ("7 gates - best 9" in the top middle), a missed one costs the streak and says *MISSED* for two seconds —
and touching the ground says *STALLED* instead, because a ground stall is not a missed gate: it used to say
MISSED for both. That is all either of them costs. Each gate
then **says which it was**: cyan while it is still coming, **green** when it was flown through, **red** when it
was missed — and a passed gate is not dropped but **drawn behind the glider and faded out towards the left rim**,
so the answer stays readable until the picture's own edge. A gate arriving slides in the same way: drawn from the
moment its leading edge crosses the right rim and brought up to full strength over a short stretch (the fade-out
takes several times as long), rather than appearing as a hard edge half-way in. Touching the ground is a stall, not a death: **a view
may not end a ride**, and a rider mid-interval must not be thrown out of it by a game.

## The graph view

The ride's own numbers as lines over time: the one view that shows the **shape** of the effort instead of a
place (Map, Distance) or an amusement (Arcade, Glider). Four lines walk left to right as the ride runs —

* the three **raw** measurements, drawn alike and thin: **power** in the app's amber, **heart rate** in the
  fault red (the colour a heart already has on every other screen), **cadence** in a pale blue of its own (the
  app's navy means *position*, and a third meaning on it would read as "this is where I am");
* the **averaged power** — the same amber, and the one heavy line on the picture, drawn over the others. It is
  an average over a **15-second** window: not the watts the ride flickered at, but the watts it *held*.

Behind that average lies the **span** the raw watts stayed inside over the same window, as a band in a
step-lighter background tone — `#303030` against the page's own dark. Nothing is filled from the bottom: the
band is a background rather than a block, so the two curves it brackets stay readable inside it, and the eye
reads the trend first and the raw wiggle second.

The legend across the top names the three measurements and shows the value each is at **now**; the time axis
under it is the ride's own clock, from its start to the second the frame is drawn in.

Every line is drawn as a **soft curve** through its own points rather than as the saw that a one-second
polyline really is: a *monotone* cubic (Fritsch–Carlson, `smooth` in `src/ui/graph.rs`), cut into short
pieces. It passes **through** every value that was ridden — the curve is a drawing of the data and not a
fitted line beside it — and its slope is limited at every point, so it can never swing above a peak or below a
trough: the picture shows no watt nobody pedalled.

**The three lines do not share a y axis**, and they cannot: watts, beats and turns are three different
quantities, and one axis for all three would be a lie about every one of them. So each line is scaled to its
own window — the smallest and largest value *it* has read, centred, and no narrower than a floor (100 W, 40 bpm,
20 rpm) so a steady line stays a steady line instead of its own sensor noise stretched to the full height. The
legend carries the numbers the shapes cannot, and a value the ride never measured (no power meter, no belt) is a
dash with **no line drawn for it** — a gap says "not measured", where a line along zero would say something
false about the ride.

It fits **both** kinds of ride, because it needs no place and no road: the samples are the recorder's own (the
one owner of the ride's history, written at one hertz), so the picture grows with the ride and is the very data
the TCX will carry.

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
