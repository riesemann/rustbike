# Getting started

## What you need

* A **smart trainer** that speaks FTMS (the app was built and ridden on a Wahoo KICKR CORE 2).
  It reports the speed — but see the wheel-setting note under *Troubleshooting*.
* Optionally a **heart-rate strap** (any BLE `0x180D`) and a **Zwift Click v2** for shifting at
  the handlebar (the app can shift from the keyboard alone).
* A Linux desktop with BlueZ. Windows and macOS share the code but have not had their build
  pass yet (M6) — the prebuilt route is in [Installing](installing.md).

Without any of that: `cargo run -- --no-ble` opens the window and drives the ride
synthetically, so you can look at everything except the trainer. Add `--speed 60` to
drive it at exactly 60 km/h (no power is simulated then); without `--speed` the demo
is power-driven, so it slows on a climb like a real ride. Such a ride is marked as the
app's own and **cannot be uploaded to Strava** — the ride list wears a lock where the upload
square would be (nothing on it was ridden).

## Build and start

If you would rather not build it at all, [Installing](installing.md) has the release's one-line installer and
its tarball.

```sh
cargo build --release              # the binary is target/release/rustbike
cargo run                          # development: opens on the home screen
```

The first start writes a commented configuration file to

```
~/.config/rustbike/config.toml
```

Every key in it may be omitted (the defaults apply), and a file you point at yourself with
`-c <path>` is never created behind your back. What the sections mean is in
[Configuration](configuration.md) and, key by key, in that file.

## Your first ride

1. `cargo run` — the home screen: *Real route* (`r`) to pick one of your own files or *Virtual
   route* (`v`) for a built-in training session, then the surface and the difficulty, then
   *Start ride* (`enter`). Picking a route and starting the ride are two steps, and the second one
   asks.
2. Get on the bike and turn the cranks. The app connects to the trainer when it opens, sends
   the slope once the FTMS handshake is through (a few seconds — the status line says when),
   and records from the first metre.
3. `t` hides everything but the small HUD, `f` fits the route into the map, `n` turns the map
   to the course, `h` shows the history.
4. `e` ends the ride. It asks whether to keep it; on "OK" the file is written and the end
   screen shows what you rode.
5. The full list of keys is in the README, section *Keys and mouse*.

## Where your data lives

| What | Where |
| --- | --- |
| Configuration | `~/.config/rustbike/config.toml` |
| Your routes | `~/.local/share/rustbike/routes` (GPX/TCX; the *Import routes* button on the settings page copies them in from a folder you pick in the desktop's file dialog) |
| Your rides | `~/.local/share/rustbike/rides` (one set of files per ride, see [Configuration](configuration.md#paths)) |
| Your Strava token | `~/.local/share/rustbike/strava-token.json` (only if you upload a ride; readable by you alone) |

Both directories are plain files: copying them somewhere is the whole backup. Nothing is
uploaded anywhere by itself — the Strava upload happens when you press *Upload* on a ride in
the list, it asks first, and the confirmation names the ride it is about. Until then the app
has not asked Strava for anything.

A ride you **do not keep** ("Discard" at the end) leaves its journal behind in `rides/`: the
samples are written from the moment the ride starts, and nothing is lost silently. Such a
journal belongs to no ride in the list, so it is tidied away once it is older than
`[record] keep_orphan_journals_days` (30 days by default; `0` keeps them forever) — the app
says so in one line when it starts and removes any. A ride that is running right now is never
touched: its journal is seconds old, and its sidecar only appears at the end.

## Modes without a window

`cargo run -- --check route.gpx` prints a route's profile, climbs and distance bins;
`--history` lists what earlier rides wrote; `--recompute` works every archived ride out
again from its journal — the journal is the ride, and the TCX and sidecar next to it are
derived from it, so a change in how they are written can be applied to rides already on
disk; `--card <ride>` draws the picture of one of them
(see [A ride's card](card.md)); `--simulate` / `--replay` write a ride without a
window; `--mqtt` prints what the app would publish to a broker. They exist so that the
app can be checked without a trainer and without getting on the bike — and so can you.
