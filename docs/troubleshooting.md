# Troubleshooting

The app logs to the terminal it was started from: which devices it found, which roles are
connected, when the slope is accepted, what a ride did. That log is the first place to look,
and the second is the status line at the bottom of the window.

## The trainer does not follow the route

* **The slope is deliberately held back for a few seconds.** The FTMS handshake has to go
  through first; the status line and the log say when the slope is being sent. On a fresh
  connection this is seconds, not minutes.
* **Devices:** the status line names the roles. `s` rescans for the shifter pucks.
* **It feels wrong rather than missing:** `d` takes 0.1 % of rolling resistance off, `D`
  (shift) puts 0.1 % on. It is the "this feels wrong" knob, and what you set is written back
  to the config when the ride ends. `[trainer.sim]` and `[surface]` are the coarser knobs.
* The trainer has to support FTMS inclination. A trainer that only sends power and takes
  resistance will show the ride but will not change it.

## The speed (and every gear) is off by a constant factor

The speed comes from the trainer, and the trainer computes it from **its own wheel setting**.
The test KICKR works out to 2.72 m per crank turn; a 700c wheel is about 2.10 m. If everything
feels roughly a third too hard — and the speeds look correspondingly high — the trainer's
wheel circumference is the reason. `[shifting] wheel_m` is the app's own copy of that number,
for the shifting hint.

## The heart-rate strap does not connect

A chest strap sleeps until it sees skin. Wear it (or wet the contacts), then start the app or
rescan. `--no-hr` deliberately leaves the strap alone.

## Shifting does not work

* Only the **right** Click v2 shell is reliable; `[shifting] pucks` defaults to `right`.
  A second shell that is paired can fight over the connection — the log says which device
  owns it.
* The pucks only advertise after being tapped. Tap once, then `s` to rescan.
* `+`/`-` need a BLE session (the gears live in the app, but they only exist once a trainer
  is connected). `.`/`,` and `[`/`]` magnify the map, not the gears.

## The map stays empty

Tiles are fetched from the internet and cached on disk; `r` retries the failed ones. Above the
configured zoom limit the default source returns blank tiles — that limit is `[tiles]
max_zoom`, and 17 is where the default source stops.

## Only the small window is there, and I cannot get back

That is the compact HUD: `t` toggles it. If `overlay_passthrough` is on, the window does not
accept mouse input at all (that is the point of it) — the way back is the `t` key alone.

## Where is my ride?

`~/.local/share/rustbike/rides`, one set of files per ride; the end screen prints the path, and
`cargo run -- --history` lists what is there. `[paths] export_dir` is where an export lands.

## The app refuses to start a route

It says why in one line: no elevation data, an empty track, a file that will not parse. That is
on purpose — a route half understood is a route the ride would be wrong on. See
[Routes](routes.md).

## Nothing arrives in Strava

The upload is not built yet (milestone M5). Nothing in the app sends a ride anywhere, and the
dry run that would show what it *would* send is `--check` for a route and `--mqtt` for a
broker.

## The fan does not move (or will not stop)

Three things, in this order:

1. **Is it assigned?** *Bluetooth devices* on the settings page: scan, then press **fan** under it. A fan
   nothing is assigned to is a fan this app never speaks to (`[devices.roles] fan`).
2. **Is something else holding it?** A SwitchBot fan is driven over Bluetooth, and only one controller can
   hold that link: Home Assistant's own integration polls it (every 30 s by default), and the phone app does
   while it is open. Pick **one owner** — the automation or this app ([`[fan]`](configuration.md#fan-a-fan-that-follows-the-watts)).
   A fan that Home Assistant is polling is also a fan whose advertisement this app reads late.
3. **Are you pedalling?** The fan follows the watts and only a *change* is a command: below the first band
   (`10 W` by default) it is off, and a ride that is paused leaves it alone. The log says what was asked
   for and what the fan answered — `fan: on at 40 % - it says running at 40 %` is a fan that obeyed,
   `fan: not reachable` is a fan that is switched off at the wall or out of range.

## Home Assistant

Two traps with their own section in the integration page: *unknown* is not *unavailable*, and
a fan that is off can ignore a percentage. See [Home Assistant](home-assistant.md#traps).

## Starting over

Delete `~/.config/rustbike/config.toml` and the app writes a fresh commented template on the
next start. Your routes and rides live in a different directory and are untouched by that.
