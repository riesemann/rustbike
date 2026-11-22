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
  it. Once the archive holds a best ride on this route, the strip carries a **ring** in the route's
  own colour where that ride was at this moment — the same mark, from the same figure, that the map
  draws on the ground and the distance bar draws on its line. It is drawn *under* the playhead, so a
  rider who has caught the reference is never hidden by it; a route with no finished ride on it yet has
  no ring, and the side column says so. **On a workout ride this strip is the workout's own**: the load the
  session prescribes as a filled shape — a **blue** wash, so the white line over it reads — stepped and ramped
  exactly as the file is, with its top edge in the app's amber (the amber is what this app says "what is asked
  of you" in, and that belongs on the line rather than on the area behind it), what was actually
  ridden over it as one thin pale line, and the same playhead walking across it. There is no road to draw
  there — a workout has no gradient — so the picture is the prescription instead of the profile, in the same
  place and in the same tones.
* **The telemetry row** — time, distance, speed, power, cadence, heart rate and the gradient, spread
  across the window, driven by `[ui] text_scale`; the **gear** closes the row at its right end, because it is
  the one value the rider changes while riding. **On a workout ride the gradient cell is the *Target*
  instead** — the load the session asks for, in watts, in the same slot and at the same size. It is the same
  question asked twice ("what am I supposed to be doing"), and the honest answer to it on a workout is watts:
  the gradient is nothing by definition there, so a `0.0 %` in that cell would be a number that means
  nothing. The **speed** is computed from the rider's power, not read
  from the trainer: `m·dv/dt = P·η/v − m·g·sin α − ½·ρ·CdA·v²`, with `m` from `[rider]`, `CdA` from
  `[rider] cda_m2` and a cap on the descent (`[rider] max_descent_kmh`). The trainer's own reported speed is
  slope-blind — the same number climbing as on the flat — so it is not the one on the screen; it travels with
  each recorded sample as `trainer_speed_kmh` instead. This is also why the ride is *slower* than it used to
  be up a climb, and why the time a route takes now matches the time it takes outside. Without power —
  `--no-ble --speed 60`, where that flag *is* the speed, or a ride with only a strap — the reported speed
  is the one there is, and it is used. A plain `--no-ble` demo is power-driven, so it climbs like a ride.
* **The side column** — what the road ahead does: the gradient in the next metres, the shifting
  hint with its excerpt of the profile, and the best-time comparison (a ring that shows "ahead
  of you" or "behind you", with the reference's best time and its date). Until a ride on this
  route exists, it says so. **On a workout ride the same column answers the workout's version of the same
  question**: the load being asked for now (large, in the app's amber) with how far into the session the ride
  is and how much of it is left, then what it changes to next and in how long, then the session's average and
  peak. A `.erg` has no gradient to look ahead at, but "how hard, for how long, and what comes after" is the
  same question — which is why it is the same place on the screen and not a panel of its own.
* **The *Distance* view** — the ride as one picture. A built-in session has no place behind it, so it is drawn
  as a **line**: the kilometres as ticks with their captions, the finish as a heavier tick, the rider as an
  arrow over it, the reference ride as a ring, and the two numbers (`x km / y km`, what is left) on a row of
  their own. A ride on a **real route** is drawn as the **route's own shape**, filling the view — the same
  picture the arcade keeps in its corner ([arcade-view.md](arcade-view.md)), north-up, the part behind the
  rider in the rider's blue and the part ahead in the line's grey, the numbers on the same row underneath.
  **The whole track is drawn first and the ridden part over it, and the ridden part is 25 % transparent** — so a
  route that comes back down its own street reads the way it is ridden: the way out is blue, the way home is the
  same grey line, and on the way home the rider sees himself riding *over* his own line with the route showing
  through under him. Neither half hides the other, which is what a solid colour on top would do — and the
  transparency is what makes that visible rather than the two colours taking turns.

A ride that is a built-in training profile has no place on a map, so it is drawn as a **line**
instead: where the ride is, where the kilometres fall, where the finish is, where the reference
was.

**What you can do**

| Key | Does |
| --- | --- |
| `space` | pause and resume — a paused ride is not auto-paused, it is *your* pause |
| `+` `-` | one gear harder / easier |
| `d` `D` | the "this feels wrong" knob: 0.1 % of rolling resistance off / on (not on a workout: its trainer is asked for a power, not a slope) |
| `e` | end the ride here (it asks whether to keep it) → [end-screen.md](end-screen.md) |
| `v` | the next view: map → distance → arcade → glider → graph → map (a session without a place skips the map; a **workout** is drawn as the graph and has nothing to cycle to, which the status line says) |
| `a` | straight to the arcade view → [arcade-view.md](arcade-view.md) (not on a workout: it has no road) |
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
