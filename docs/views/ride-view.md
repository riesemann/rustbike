# Ride view

The ride itself: pick a route on the home screen, or `cargo run -- route.gpx`.

<!-- screenshot: docs/views/screenshots/ride-view.png -->

**The hardware is already in.** The connection is opened on the home screen (the **Connect** button)
and its start-up rows are shown *there* ([home-screen.md](home-screen.md)). This view therefore has no
checklist to make room for: it opens on a trainer that has already been handed over, and the whole
window belongs to the ride. The status line in the foot says the **ride's state** and nothing else about
the connection — repeating which device the app is talking to was the home screen's job, and a ride view
that repeats it only costs the space the block was moved out of.

The **state** (`riding`, `paused`, `finished`) is not in that line either: it is the **headline of the
side column**, right-aligned above everything else and cut off by a line, in the column where the ride's
own numbers live ([the map](navigation-view.md) view's AHEAD column, BEST TIME under it). One word among
faults was read as one of them.

What the status line does keep is a **fault**: a role that was connected in *this* ride and went away
during it is named (red cross), because that is why the resistance or the heart rate stopped meaning
anything. A role that never arrived is not named at all, so a rider without a strap does not read
`strap x` for an hour.
And a ride that ends by **handing its hardware back** — the trainer, the strap and the remote stay
connected while the next route is chosen — is the normal case, not a fault.

**What is on it**

* **The map** — OSM raster tiles, the route drawn over them, coloured by gradient (green
  through yellow to red), the current position as an arrow pointing where the route goes.
* **The elevation profile** along the bottom, with a playhead for where the ride is: the
  vertical scale fits itself to the route, and the strip is only as tall as the window leaves
  it. A faded marker for the best ride on this route walks along it when the archive has one.
* **The telemetry row** — gear, time, distance, speed, power, cadence and heart rate, spread
  across the window, driven by `[ui] text_scale`. The **speed** is computed from the rider's power, not read
  from the trainer: `m·dv/dt = P·η/v − m·g·sin α − ½·ρ·CdA·v²`, with `m` from `[rider]`, `CdA` from
  `[rider] cda_m2` and a cap on the descent (`[rider] max_descent_kmh`). The trainer's own reported speed is
  slope-blind — the same number climbing as on the flat — so it is not the one on the screen; it travels with
  each recorded sample as `trainer_speed_kmh` instead. This is also why the ride is *slower* than it used to
  be up a climb, and why the time a route takes now matches the time it takes outside. Without power (the
  `--no-ble` demo) the reported speed is used.
* **The side column** — what the road ahead does: the gradient in the next metres, the shifting
  hint with its excerpt of the profile, and the best-time comparison (a ring that shows "ahead
  of you" or "behind you", with the reference's best time and its date). Until a ride on this
  route exists, it says so.

A ride that is a built-in training profile has no place on a map, so it is drawn as a **line**
instead: where the ride is, where the kilometres fall, where the finish is, where the reference
was.

**What you can do**

| Key | Does |
| --- | --- |
| `space` | pause and resume — a paused ride is not auto-paused, it is *your* pause |
| `+` `-` | one gear harder / easier |
| `d` `D` | the "this feels wrong" knob: 0.1 % of rolling resistance off / on |
| `e` | end the ride here (it asks whether to keep it) → [end-screen.md](end-screen.md) |
| `v` | the next view: map → distance → arcade → glider → map (a session without a place skips the map) |
| `a` | straight to the arcade view → [arcade-view.md](arcade-view.md) |
| `t` | the compact HUD → [compact-hud.md](compact-hud.md) |
| `n` | the navigation view → [navigation-view.md](navigation-view.md) |
| `f` | fit the whole route into the map (leaves the navigation view) |
| `h` | the history → [history.md](history.md) |
| `.` `,` | magnify / shrink the map (the tiles are not re-fetched, they are scaled) |
| `r` | retry tiles that failed to load |
| `s` | rescan for the shifter pucks (they advertise only once tapped) |

The ride starts itself when the window opens — there is no "go" key — and recording begins with
the first metre. The slope is sent to the trainer once the FTMS handshake is through, a few
seconds in; the status line says when.
