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
| `[shifting]` | `default_gear`, the trainer's implied wheel (`wheel_m`), your bike's (`bike_m`), the RideOn handshake, and which Click shells are used |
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

## Editing it by hand

The file is meant to be edited: the template's comments carry the units and the allowed
values. After a change the app has to be started again — the settings page writes live, a
hand edit is read at startup. If a hand edit breaks the file, the next start says so and
refuses to run rather than guessing; the message names the line and the type it expected.
