# Ride view

The ride itself: pick a route on the home screen, or `cargo run -- route.gpx`.

<!-- screenshot: docs/views/screenshots/ride-view.png -->

**What is on it**

* **The map** — OSM raster tiles, the route drawn over them, coloured by gradient (green
  through yellow to red), the current position as an arrow pointing where the route goes.
* **The elevation profile** along the bottom, with a playhead for where the ride is: the
  vertical scale fits itself to the route, and the strip is only as tall as the window leaves
  it. A faded marker for the best ride on this route walks along it when the archive has one.
* **The telemetry row** — gear, time, distance, speed, power, cadence and heart rate, spread
  across the window, driven by `[ui] text_scale`.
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
