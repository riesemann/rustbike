# Troubleshooting

The app logs to the terminal it was started from: which devices it found, which roles are
connected, when the slope is accepted, what a ride did. That log is the first place to look,
and the second is the status line at the bottom of the window.

The slope is re-sent about once a second, so its acknowledgements are printed in full for the
first few and after that as a running count every hundredth — a line each would bury everything
else in the log.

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

The setup itself (registering the API application, the callback domain, the config keys) is
[Strava](strava.md) — if you have not done that yet, start there. What follows is what to check when it is set
up and a ride still does not arrive; each point is what the app tells you if it is that. (If you would rather
not register an application at all, a ride can also be handed over by hand: the row's **manual** square — see
[Strava](strava.md#uploading-without-an-api-application). That way reports nothing back, so there is no line
in the foot and no tick for it below.)

1. **Is the offer there at all?** The *Upload* button at the end of a row in the ride list (`h`). No
   button means `[strava] enabled = false`, or the row already says *Uploaded*. `client_id` and
   `client_secret` empty is not a fault on a ride you did not upload: the app says so when you press it.
2. **Did the ride get written?** Only a **finished** ride is in the list — a ride that was still running
   has a journal and no record yet, so it is not listed at all. `cargo run -- --history` says what is.
3. **What did the line in the foot say?** It is one line and it is the whole story: *Uploading …*, then
   *&lt;ride&gt; is on Strava (activity …)*, or a fault in red. A fault is not retried by itself — press the
   button again; the ride is untouched either way, because it is only marked once Strava has confirmed it.
4. **"is already on Strava - nothing was uploaded"** is Strava answering *duplicate*: it matched the file to
   an activity it already has, and it names the one it kept. Nothing was created twice, and the row is
   marked as uploaded from then on.
5. **"not connected to Strava yet"** means there is no usable token — never connected, the token file was
   deleted, or the permission was granted without the upload scope. The box offers *Connect*, and a browser
   opens on Strava's own page; allow the upload there and the ride you were pressing goes over on its own.
   If the browser never comes back, the port is the thing to check (`[strava] redirect_port`) — the app
   has to be listening on it, and the callback **domain** must be `127.0.0.1` in your API application.

6. **Where is the picture?** It is **not** on Strava, and it cannot be: the public API takes no media, so the
   app draws the card as a file — the **picture square** in the ride's row does it and shows the file in your
   file manager, `--card <ride>` does it without a window, and after an upload the foot names the file it
   wrote — and you drag it onto the activity yourself (activity → pencil → the **Media** box → drag → Save).
   Where the ride is already on Strava, that square opens the activity's edit page for you as well, so the
   Media box is already on screen. See [A ride's card](card.md).

Neither the unit nor the type is configurable: the upload always marks the activity as **ridden on a
trainer** and asks for the type **`VirtualRide`** (both constants, no switch), because a TCX saying
`Sport="Biking"` would become a plain outdoor ride. Everything that lands in Strava can only be deleted
there — the app has no permission to touch your activities, by design.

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
